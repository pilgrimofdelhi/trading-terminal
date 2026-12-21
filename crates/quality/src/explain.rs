//! A score's reasons in plain words, from each feature's contribution to it
//! ([`crate::gbdt::Gbdt::contributions`]): the two or three that lifted it
//! most, and the one or two that held it back most, each said with its value
//! ("Strong RS (92)", "3 pocket pivots in 20 days", "Market in uptrend").

use crate::features::*;

/// A phrase for feature `f` at value `v`, as a reason for (`up`) or against the setup.
pub fn phrase(f: usize, v: f32, up: bool) -> Option<String> {
    let has = v.is_finite();
    let s = match f {
        RS if has => {
            if up { format!("Strong RS ({v:.0})") } else { format!("Weak RS ({v:.0})") }
        }
        RVOL if has => {
            if v >= 1.2 { format!("Heavy volume ({v:.1}× normal)") } else { format!("Light volume ({v:.1}× normal)") }
        }
        PP_TODAY if has => {
            if v >= 1.0 { "Pocket pivot today".into() } else { "No pocket pivot today".into() }
        }
        PP_20 if has => match v as u32 {
            0 => "No pocket pivots in 20 days".into(),
            1 => "1 pocket pivot in 20 days".into(),
            n => format!("{n} pocket pivots in 20 days"),
        },
        TIGHT if has => {
            if up { "Tight base".into() } else { "Loose, wide base".into() }
        }
        FROM_HIGH if has => {
            if v > -3.0 { "At its 52-week high".into() } else if up { format!("{:.0}% under its 52-week high", -v) } else { format!("Far from its high ({:.0}% under)", -v) }
        }
        VS50 if has => {
            if v < 0.0 { "Below its 50-day average".into() } else if up { "Above its 50-day average".into() } else { format!("Stretched {v:.0}% above its 50-day") }
        }
        VS200 if has => {
            if v < 0.0 { "Below its 200-day average".into() } else if up { "Above its 200-day average".into() } else { format!("Stretched {v:.0}% above its 200-day") }
        }
        SLOPE50 if has => {
            if v > 0.0 { "Rising 50-day average".into() } else { "Flat or falling 50-day average".into() }
        }
        SALES => {
            if !has { "No recent results".into() } else if up { format!("Sales up {v:.0}% on a year ago") } else { format!("Sales {v:+.0}% on a year ago") }
        }
        PROFIT => {
            if !has { "Profit growth unknown".into() } else if up { format!("Profit up {v:.0}% on a year ago") } else { format!("Profit {v:+.0}% on a year ago") }
        }
        GROUP if has => {
            if v >= 50.0 { "Strong industry".into() } else { "Weak industry".into() }
        }
        P_UP if has => {
            if v >= 0.6 { "Market in uptrend".into() } else if v >= 0.3 { "Market mixed".into() } else { "Market not in uptrend".into() }
        }
        STATE if has => match v as u32 {
            2 => "Market in uptrend".into(),
            1 => "Market choppy".into(),
            _ => "Market in downtrend".into(),
        },
        VOL_PCT if has => {
            if v <= 40.0 { "Calm for this stock".into() } else if v >= 80.0 { "Unusually volatile for this stock".into() } else { "Normal volatility".into() }
        }
        GAP if has => {
            if v >= 1.0 { format!("Gapped up {v:.1}%") } else if v <= -1.0 { format!("Gapped down {:.1}%", -v) } else { "No gap".into() }
        }
        SCREENS if has => {
            if v >= 2.0 { format!("On {v:.0} screens") } else { "On one screen only".into() }
        }
        ATR_PCT if has => {
            if up { format!("Daily range {v:.1}%") } else if v >= 4.0 { format!("Wild daily swings ({v:.1}%)") } else { format!("Daily range {v:.1}%") }
        }
        SCREEN_REC if has => {
            if up { "This screen has worked better than most".into() } else { "This screen's record is weak".into() }
        }
        _ => return None,
    };
    Some(s)
}

/// The reasons for and against, strongest first: at most `n_for` and `n_against`,
/// each with a contribution of at least `min` (log-odds), one phrase each.
pub fn reasons(x: &[f32], contrib: &[f64], n_for: usize, n_against: usize, min: f64) -> (Vec<String>, Vec<String>) {
    let mut order: Vec<usize> = (0..contrib.len().min(x.len())).collect();
    order.sort_by(|&a, &b| contrib[b].total_cmp(&contrib[a]).then(a.cmp(&b)));
    let pick = |it: &mut dyn Iterator<Item = &usize>, up: bool, n: usize| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for &f in it {
            if out.len() >= n || (if up { contrib[f] < min } else { contrib[f] > -min }) {
                break;
            }
            // The market's two features say one thing: once.
            if let Some(p) = phrase(f, x[f], up)
                && !out.contains(&p)
            {
                out.push(p);
            }
        }
        out
    };
    let ups = pick(&mut order.iter(), true, n_for);
    let downs = pick(&mut order.iter().rev(), false, n_against);
    (ups, downs)
}

/// "Strong RS (92), 3 pocket pivots in 20 days, tight base; market in uptrend":
/// the reasons as one line, the market's part after a semicolon.
pub fn line(reasons: &[String]) -> String {
    let (market, rest): (Vec<&String>, Vec<&String>) = reasons.iter().partition(|r| r.starts_with("Market"));
    let lower = |s: &str| {
        let mut c = s.chars();
        c.next().map_or(String::new(), |f| f.to_lowercase().collect::<String>() + c.as_str())
    };
    let parts: Vec<String> = rest.iter().enumerate().map(|(i, r)| if i == 0 || r.starts_with("RS") { r.to_string() } else { lower(r) }).collect();
    let tail: Vec<String> = market.iter().map(|m| if parts.is_empty() { m.to_string() } else { lower(m) }).collect();
    match (parts.is_empty(), tail.is_empty()) {
        (true, _) => tail.join(", "),
        (false, true) => parts.join(", "),
        (false, false) => format!("{}; {}", parts.join(", "), tail.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strongest_reasons_in_plain_words() {
        let mut x = [f32::NAN; F];
        x[RS] = 92.0;
        x[PP_20] = 3.0;
        x[TIGHT] = 2.1;
        x[P_UP] = 0.82;
        x[STATE] = 2.0;
        x[VS50] = 24.0;
        let mut c = [0.0; F];
        c[RS] = 0.30;
        c[PP_20] = 0.20;
        c[TIGHT] = 0.12;
        c[P_UP] = 0.10;
        c[STATE] = 0.09;
        c[VS50] = -0.15;
        let (up, down) = reasons(&x, &c, 4, 2, 0.02);
        assert_eq!(up, ["Strong RS (92)", "3 pocket pivots in 20 days", "Tight base", "Market in uptrend"]);
        assert_eq!(down, ["Stretched 24% above its 50-day"]);
        assert_eq!(line(&up), "Strong RS (92), 3 pocket pivots in 20 days, tight base; market in uptrend");
        // The market's two features once.
        let (up, _) = reasons(&x, &c, 5, 0, 0.02);
        assert_eq!(up.iter().filter(|r| r.starts_with("Market")).count(), 1);
        // Nothing worth saying: nothing said.
        let (up, down) = reasons(&x, &[0.001; F], 3, 2, 0.02);
        assert!(up.is_empty() && down.is_empty());
    }

    #[test]
    fn every_feature_has_words() {
        for (f, name) in NAMES.iter().enumerate() {
            assert!(phrase(f, 1.0, true).is_some() && phrase(f, 1.0, false).is_some(), "{name}");
        }
        assert_eq!(phrase(SALES, f32::NAN, false).as_deref(), Some("No recent results"));
        assert_eq!(line(&["Market in uptrend".to_string()]), "Market in uptrend");
    }
}
