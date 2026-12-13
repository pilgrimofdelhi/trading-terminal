//! Each stock's industry, sector and themes, from the CSV files under
//! `assets/sectors/` (built into the server):
//!
//! - `screener-industries.csv` and `stockedge-industries.csv`: an industry a
//!   row and its NSE tickers, Screener's names taken first, StockEdge's for
//!   the stocks Screener's do not name;
//! - `stockedge-to-screener.csv`: each of StockEdge's industry names as one
//!   of Screener's, so every stock is named in Screener's words;
//! - `industry-sectors.csv`: each industry's sector, one of the 22 of NSE's
//!   industry classification (the SEBI-mandated one);
//! - `themes.csv`: each theme, the industries all of whose stocks are in it
//!   and the stocks named besides.
//!
//! A day's snapshot of every sector, industry and theme is worked out from the
//! stocks' health (screens.rs) after each rebuild: how many rose and fell, the
//! average change, the share above the 50-day average, the average returns
//! and against NIFTY 50, and the median RS.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde::Serialize;

use crate::screens::Health;

const SCREENER: &str = include_str!("../../../assets/sectors/screener-industries.csv");
const STOCKEDGE: &str = include_str!("../../../assets/sectors/stockedge-industries.csv");
const FOLD: &str = include_str!("../../../assets/sectors/stockedge-to-screener.csv");
const SECTORS: &str = include_str!("../../../assets/sectors/industry-sectors.csv");
const THEMES: &str = include_str!("../../../assets/sectors/themes.csv");

/// A CSV line's fields, double quotes respected.
fn fields(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|f| f.trim().to_string()).collect()
}

fn rows(text: &str) -> impl Iterator<Item = Vec<String>> + '_ {
    text.lines()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(fields)
}

struct Theme {
    name: String,
    industries: HashSet<String>,
    symbols: HashSet<String>,
}

pub struct Map {
    industry_of: HashMap<String, String>,
    sector_of: HashMap<String, String>,
    themes: Vec<Theme>,
}

/// What a stock is, as the files say: its industry, sector and themes.
#[derive(Clone, Debug, Default, Serialize, serde::Deserialize, PartialEq)]
pub struct Class {
    pub industry: Option<String>,
    pub sector: Option<String>,
    pub themes: Vec<String>,
}

impl Map {
    pub fn parse(screener: &str, stockedge: &str, fold: &str, sectors: &str, themes: &str) -> Self {
        let fold: HashMap<String, String> = rows(fold)
            .filter_map(|r| Some((r.first()?.clone(), r.get(1)?.clone())))
            .collect();
        let mut industry_of = HashMap::new();
        // StockEdge's first, in Screener's words, then Screener's over them: Screener's stand where both name a stock.
        for (text, folded) in [(stockedge, true), (screener, false)] {
            for r in rows(text) {
                let (Some(industry), Some(symbols)) = (r.first(), r.get(1)) else {
                    continue;
                };
                let industry = if folded {
                    fold.get(industry)
                        .cloned()
                        .unwrap_or_else(|| industry.clone())
                } else {
                    industry.clone()
                };
                for s in symbols.split_whitespace() {
                    industry_of.insert(s.to_ascii_uppercase(), industry.clone());
                }
            }
        }
        let sector_of = rows(sectors)
            .filter_map(|r| Some((r.first()?.clone(), r.get(1)?.clone())))
            .collect();
        let themes = rows(themes)
            .filter_map(|r| {
                Some(Theme {
                    name: r.first()?.clone(),
                    industries: r
                        .get(1)
                        .map(|i| {
                            i.split(';')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect()
                        })
                        .unwrap_or_default(),
                    symbols: r
                        .get(2)
                        .map(|s| s.split_whitespace().map(str::to_ascii_uppercase).collect())
                        .unwrap_or_default(),
                })
            })
            .collect();
        Self {
            industry_of,
            sector_of,
            themes,
        }
    }

    /// The map the files under `assets/sectors/` make, read once.
    pub fn get() -> &'static Map {
        static MAP: OnceLock<Map> = OnceLock::new();
        MAP.get_or_init(|| Map::parse(SCREENER, STOCKEDGE, FOLD, SECTORS, THEMES))
    }

    pub fn class_of(&self, ticker: &str) -> Class {
        let ticker = ticker.to_ascii_uppercase();
        let industry = self.industry_of.get(&ticker).cloned();
        let sector = industry
            .as_ref()
            .and_then(|i| self.sector_of.get(i))
            .cloned();
        let themes = self
            .themes
            .iter()
            .filter(|t| {
                t.symbols.contains(&ticker)
                    || industry.as_ref().is_some_and(|i| t.industries.contains(i))
            })
            .map(|t| t.name.clone())
            .collect();
        Class {
            industry,
            sector,
            themes,
        }
    }
}

/// One sector's, industry's or theme's day.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Group {
    /// `sector`, `industry` or `theme`.
    pub kind: &'static str,
    pub name: String,
    /// An industry's sector.
    pub sector: Option<String>,
    /// Its stocks traded on the day, as the page names them.
    pub markets: Vec<String>,
    pub advancing: u32,
    pub declining: u32,
    /// The day's average change, in percent, each stock weighed alike.
    pub change: f64,
    /// Of its stocks with 50 days behind them, the share above their 50-day average.
    pub above50: Option<f64>,
    pub ret1m: Option<f64>,
    pub ret3m: Option<f64>,
    /// Its average 3-month return less NIFTY 50's, in percentage points.
    pub vs_nifty3m: Option<f64>,
    pub rs: Option<u8>,
}

fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

/// Every sector's, industry's and theme's day from its stocks' health; `classes`
/// each stock's class by its market, `nifty3m` NIFTY 50's 3-month return.
pub fn groups(
    health: &[Health],
    classes: &HashMap<String, Class>,
    nifty3m: Option<f64>,
) -> Vec<Group> {
    let mut by: HashMap<(&'static str, String), (Option<String>, Vec<&Health>)> = HashMap::new();
    for h in health {
        let Some(c) = classes.get(&h.market) else {
            continue;
        };
        if let Some(s) = &c.sector {
            by.entry(("sector", s.clone())).or_default().1.push(h);
        }
        if let Some(i) = &c.industry {
            let e = by.entry(("industry", i.clone())).or_default();
            e.0 = c.sector.clone();
            e.1.push(h);
        }
        for t in &c.themes {
            by.entry(("theme", t.clone())).or_default().1.push(h);
        }
    }
    let mut out: Vec<Group> = by
        .into_iter()
        .map(|((kind, name), (sector, list))| {
            let pick = |f: fn(&Health) -> Option<f64>| {
                list.iter().filter_map(|h| f(h)).collect::<Vec<f64>>()
            };
            let ret3m = mean(&pick(|h| h.ret3m));
            let above: Vec<bool> = list
                .iter()
                .filter_map(|h| h.sma50.map(|a| h.close > a))
                .collect();
            let mut rs: Vec<u8> = list.iter().filter_map(|h| h.rs).collect();
            rs.sort_unstable();
            Group {
                kind,
                name,
                sector,
                markets: list.iter().map(|h| h.market.clone()).collect(),
                advancing: list.iter().filter(|h| h.change > 0.0).count() as u32,
                declining: list.iter().filter(|h| h.change < 0.0).count() as u32,
                change: mean(&list.iter().map(|h| h.change).collect::<Vec<_>>()).unwrap_or(0.0),
                above50: (!above.is_empty()).then(|| {
                    above.iter().filter(|a| **a).count() as f64 / above.len() as f64 * 100.0
                }),
                ret1m: mean(&pick(|h| h.ret1m)),
                ret3m,
                vs_nifty3m: ret3m.zip(nifty3m).map(|(a, n)| a - n),
                rs: rs.get(rs.len() / 2).copied(),
            }
        })
        .collect();
    out.sort_by(|a, b| a.kind.cmp(b.kind).then(b.change.total_cmp(&a.change)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_name_industries_sectors_and_themes() {
        let map = Map::parse(
            "industry,symbols\nAerospace & Defense,HAL BEL\nRailway Wagons,TITAGARH\n",
            "industry,symbols\nDefence,HAL\nPlastic Products,SUPREMEIND\n",
            "stockedge,screener\nPlastic Products,Plastic Products - Industrial\n",
            "industry,sector\nAerospace & Defense,Capital Goods\nRailway Wagons,Capital Goods\nPlastic Products - Industrial,Capital Goods\n",
            "theme,industries,symbols\nDefence,Aerospace & Defense,PARAS\nRailways,Railway Wagons,RVNL\nPSU,,HAL\n",
        );
        let hal = map.class_of("HAL");
        assert_eq!(
            (hal.industry.as_deref(), hal.sector.as_deref()),
            (Some("Aerospace & Defense"), Some("Capital Goods")),
            "Screener's name over StockEdge's"
        );
        assert_eq!(hal.themes, ["Defence", "PSU"]);
        assert_eq!(
            map.class_of("SUPREMEIND").industry.as_deref(),
            Some("Plastic Products - Industrial"),
            "StockEdge's where Screener has none, in Screener's words"
        );
        assert_eq!(
            map.class_of("SUPREMEIND").sector.as_deref(),
            Some("Capital Goods")
        );
        assert_eq!(
            map.class_of("PARAS").themes,
            ["Defence"],
            "named in a theme, with no industry"
        );
        assert_eq!(map.class_of("TITAGARH").themes, ["Railways"]);
        assert_eq!(map.class_of("NOPE"), Class::default());
    }

    #[test]
    fn the_built_in_files_read() {
        let map = Map::get();
        assert!(
            map.industry_of.len() > 2000,
            "{} stocks",
            map.industry_of.len()
        );
        assert_eq!(
            map.sector_of.values().collect::<HashSet<_>>().len(),
            22,
            "NSE's 22 sectors"
        );
        assert!(map.themes.len() >= 30, "{} themes", map.themes.len());
        assert!(
            map.industry_of.values().collect::<HashSet<_>>().len() <= 190,
            "Screener's names only"
        );
        assert!(
            map.class_of("RVNL")
                .themes
                .contains(&"Railways".to_string())
        );
        assert!(
            map.industry_of
                .values()
                .all(|i| map.sector_of.contains_key(i)),
            "every industry has its sector"
        );
    }
}
