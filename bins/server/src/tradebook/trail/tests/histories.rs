//! Many invented histories, each evening's look held against a slow and plain reckoning written apart from it.
//!
//! The plain one knows what happened and when: it goes through every day from the first buy in that day's own rupees, buys
//! and sells, and brings its two prices (the average and the highest close) across an event as it comes to it. It shares
//! nothing with `trail` but the two percentages. What each event did it is told by the maker of the history, where `trail` has to
//! find out from bars scaled afterwards, a file that may be days late, Dhan's average and his answer.

use super::*;

/// Numbers that are the same each time.
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn within(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() * n as f64) as usize
    }
    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Split,
    /// A demerger the exchange adjusts for, and one it never does.
    Demerger,
    Unrecorded,
    /// A real fall of half in a day.
    Crash,
    Dividend,
}
/// `i`, the day's place; `file`, the place of the day whose evening's file first has it; `dhan`, from which day Dhan's average has it.
#[derive(Clone, Copy, Debug)]
struct Happened {
    i: usize,
    what: What,
    f: f64,
    amount: f64,
    file: usize,
    dhan: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Of {
    Book,
    Dhan,
    /// Some with each.
    Both,
    Page,
}
#[derive(Debug)]
struct History {
    days: Vec<i64>,
    /// The closes in the rupees of their own day.
    raw: Vec<f64>,
    events: Vec<Happened>,
    /// Day, shares (sold below zero), price, at Dhan: the first is the first buy.
    trades: Vec<(usize, f64, f64, bool)>,
    set: usize,
    first: f64,
    trail: f64,
    of: Of,
}

fn cents(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn made(d: &mut Dice) -> History {
    let days: Vec<i64> = (day("2026-11-02")..).filter(|x| trading(*x)).take(50).collect();
    let of = d.one(&[Of::Book, Of::Dhan, Of::Both, Of::Page]);
    let mut events: Vec<Happened> = Vec::new();
    let mut i = 3 + d.below(12);
    while i < 45 {
        let what = d.one(&[What::Split, What::Split, What::Demerger, What::Demerger, What::Unrecorded, What::Crash, What::Dividend]);
        let f = match what {
            What::Split => d.one(&[0.1, 0.2, 0.5, 2.0 / 3.0, 0.8]),
            What::Demerger => d.within(0.4, 0.97),
            What::Unrecorded | What::Crash => d.within(0.35, 0.6),
            What::Dividend => 1.0 - d.one(&[0.02, 0.07, 0.15, 0.4]),
        };
        // A file late over a smaller step cannot be told from a fall by anybody.
        let late = matches!(what, What::Split | What::Demerger) && f < 0.6 && d.next() < 0.4;
        let takes = d.one(&[0, 1, 2, 4]);
        let dhan = match what {
            What::Split => Some(i + takes),
            What::Demerger | What::Unrecorded => (d.next() < 0.5).then_some(i + 1 + takes),
            _ => None,
        };
        events.push(Happened { i, what, f, amount: 0.0, file: i + if late { 1 + d.below(3) } else { 0 }, dhan });
        i += 9 + d.below(14);
    }
    let mut raw = vec![d.within(800.0, 4000.0)];
    let drift = d.within(-0.012, 0.012);
    for i in 1..days.len() {
        let was = raw[i - 1];
        let step = 1.0 + (drift + d.within(-0.035, 0.035)) + if d.next() < 0.04 { -0.09 } else { 0.0 };
        raw.push(cents(match events.iter_mut().find(|e| e.i == i) {
            // Nobody but the price itself says by how much.
            Some(e) if e.what == What::Unrecorded || e.what == What::Crash || e.file > i => was * e.f,
            Some(e) if e.what == What::Dividend => {
                e.amount = cents(was * (1.0 - e.f));
                e.f = 1.0 - e.amount / was;
                was * e.f * step
            }
            Some(e) => was * e.f * step,
            None => was * step,
        }));
    }
    let start = d.below(3);
    // A share or three each day into hundreds or thousands, as well as the odd larger one.
    let sip = of != Of::Page && d.next() < 0.35;
    let most = if sip { d.one(&[500.0, 1000.0, 3000.0]) } else { 1000.0 };
    let mut trades = vec![(start, most, raw[start], of == Of::Dhan)];
    if of == Of::Both {
        trades.push((start, (most * d.within(0.3, 2.0)).round(), cents(raw[start] * d.within(0.7, 1.0)), true));
    }
    let first = trades.len();
    let set = start + d.below(40 - start);
    // None while a split is on its way to the file or to Dhan: no list of trades says of which shares they are.
    let settled = |i: usize| !events.iter().any(|e| i >= e.i && i <= e.file.max(if e.what == What::Split { e.dhan.unwrap_or(0) } else { 0 }));
    let at_dhan = |d: &mut Dice| of == Of::Dhan || of == Of::Both && d.next() < 0.6;
    for i in start + 1..days.len() {
        if of != Of::Page && settled(i) && d.next() < 0.08 {
            let share = if d.next() < 0.5 { d.within(0.2, 1.5) } else { -d.within(0.1, 0.4) };
            trades.push((i, share, raw[i], at_dhan(d)));
        } else if sip && settled(i) {
            // Whole shares already: told from a part of what is held by being one or more.
            let shares = d.one(&[1.0, 1.0, 1.0, 3.0]);
            trades.push((i, 10.0 + shares, raw[i], at_dhan(d)));
        }
    }
    // Shares, from the part of what is held each was drawn as.
    for dhan in [false, true] {
        let (mut held, mut last) = (0.0, 0);
        for (k, t) in trades.iter_mut().enumerate().filter(|(_, t)| t.3 == dhan) {
            held /= events.iter().filter(|e| e.what == What::Split && e.i <= t.0 && e.i > last).map(|e| e.f).product::<f64>();
            last = t.0;
            if k >= first {
                t.1 = if t.1 > 10.0 { t.1 - 10.0 } else { (t.1 * held).round() };
            }
            held += t.1;
        }
    }
    History { days, raw, events, trades, set, first: d.one(&[15.0, 15.0, 8.0, 25.0]), trail: d.one(&[20.0, 20.0, 10.0, 30.0]), of }
}

impl History {
    fn day(&self, i: usize) -> String {
        day_str(self.days[i])
    }
    /// What is in the exchange's file by the evening of day `now`.
    fn filed(&self, now: usize) -> impl Iterator<Item = &Happened> {
        self.events.iter().filter(move |e| matches!(e.what, What::Split | What::Demerger) && e.file <= now)
    }
    fn prices(&self, now: usize) -> Days {
        let bar = |i: usize| cents(self.filed(now).filter(|e| e.i > i).fold(self.raw[i], |c, e| c * e.f));
        let mut notices = Vec::new();
        for e in self.events.iter().filter(|e| e.what == What::Dividend && e.i <= now + 1) {
            notices.push((self.days[e.i], format!("INTDIV - RS {} PER SH", e.amount)));
            // Put off by nine days, or amended: one all the same.
            if e.i % 3 == 0 {
                notices.push((self.days[e.i] - 9, format!("INTDIV - RS {} PER SH", e.amount)));
            }
            if e.i % 4 == 1 {
                notices.push((self.days[e.i], format!("INTDIV - RS {} PER SH", cents(e.amount * 0.9))));
            }
            if e.i % 2 == 0 {
                notices.push((self.days[e.i], format!("INTERIM DIVIDEND RS {} PER SHARE", e.amount)));
            }
        }
        let events = self.filed(now).map(|e| Event { day: self.days[e.i], factor: e.f, kind: if e.what == What::Split { Kind::Split } else { Kind::Other } });
        Days((0..=now).map(|i| (self.days[i], bar(i))).collect(), events.collect(), notices)
    }
    /// The list of splits: those in the bars of `now`, and one of the next morning, listed ahead.
    fn today(&self, now: usize) -> Today {
        let action = |e: &Happened| Action { day: self.days[e.i], factor: e.f, words: "a split".into() };
        let done = self.filed(now).filter(|e| e.what == What::Split).map(action).collect();
        let ahead = self.events.iter().filter(|e| e.what == What::Split && e.i == now + 1 && e.file == e.i).map(action).collect();
        let a = Actions { built: self.days[now], traded: self.days[now], done, ahead, last: self.raw[now], ..Actions::default() };
        Arc::new(move |_| Some((a.clone(), None)))
    }
    /// The tradebook's shares first in, first out, in the bars' shares.
    fn lots(&self, now: usize) -> Vec<(usize, f64, f64)> {
        let mut lots: Vec<(usize, f64, f64)> = Vec::new();
        for i in 0..=now {
            for e in self.filed(now).filter(|e| e.what == What::Split && e.i == i) {
                lots.iter_mut().for_each(|l| *l = (l.0, l.1 / e.f, l.2 * e.f));
            }
            for &(_, qty, price, _) in self.trades.iter().filter(|t| t.0 == i && (!t.3 || self.of == Of::Page)) {
                if qty > 0.0 {
                    lots.push((i, qty, price));
                    continue;
                }
                let mut left = -qty;
                while left > 1e-9 {
                    let take = left.min(lots[0].1);
                    lots[0].1 -= take;
                    left -= take;
                    if lots[0].1 <= 1e-9 {
                        lots.remove(0);
                    }
                }
            }
        }
        lots
    }
    /// Shares and average as Dhan has them, pooled: an event is in them once Dhan has got to it, a dividend never.
    fn at_dhan(&self, now: usize) -> (f64, f64) {
        let (qty, avg) = self.pooled(0, (0.0, 0.0), now, now, |e| e.dhan.is_some_and(|d| d <= now));
        (qty, cents(avg))
    }
    /// Dhan's shares at their true cost, in the rupees of day `now`, with trades up to `upto`: from the evening the stop was
    /// set, before which only Dhan's own figure is known.
    fn cost(&self, upto: usize, now: usize) -> (f64, f64) {
        self.pooled(self.set + 1, self.at_dhan(self.set), upto, now, |e| self.counts(e, now))
    }
    fn pooled(&self, begin: usize, (mut qty, mut avg): (f64, f64), upto: usize, now: usize, counts: impl Fn(&Happened) -> bool) -> (f64, f64) {
        for i in begin..=now {
            for e in self.events.iter().filter(|e| e.i == i && counts(e)) {
                avg *= e.f;
                qty /= if e.what == What::Split { e.f } else { 1.0 };
            }
            for &(_, q, price, _) in self.trades.iter().filter(|t| t.3 && t.0 == i && t.0 <= upto) {
                avg = if q > 0.0 { (qty * avg + q * price) / (qty + q) } else { avg };
                qty += q;
            }
        }
        (qty, avg)
    }
    /// Whether an event moves the level by the evening of `now`: a crash never; one nobody recorded only if he had the stop and was asked.
    fn counts(&self, e: &Happened, now: usize) -> bool {
        match e.what {
            What::Crash => false,
            What::Unrecorded => e.i > self.set,
            What::Dividend => 1.0 - e.f >= 0.05,
            What::Split | What::Demerger => e.file <= now || e.i > self.set,
        }
    }
    /// The first buy of what was held when it was set.
    fn since(&self) -> usize {
        if matches!(self.of, Of::Book | Of::Both) { self.lots(self.set)[0].0 } else { self.trades[0].0 }
    }

    /// The level on the evening of `now`, in its rupees, with his trades up to `upto`.
    fn plain(&self, now: usize, upto: usize) -> f64 {
        let (mut high, mut lots) = (0.0f64, Vec::<(f64, f64)>::new());
        for i in 0..=now {
            for e in self.events.iter().filter(|e| e.i == i && self.counts(e, now)) {
                high *= e.f;
                for l in &mut lots {
                    *l = if e.what == What::Split { (l.0 / e.f, l.1 * e.f) } else { (l.0, l.1 * e.f) };
                }
            }
            for &(_, q, price, _) in self.trades.iter().filter(|t| !t.3 && t.0 == i && i <= upto) {
                if q > 0.0 {
                    lots.push((q, price));
                    continue;
                }
                let mut left = -q;
                for l in &mut lots {
                    let take = left.min(l.0);
                    l.0 -= take;
                    left -= take;
                }
            }
            if i >= self.since() {
                high = high.max(self.raw[i]);
            }
        }
        if matches!(self.of, Of::Dhan | Of::Both) {
            lots.push(self.cost(upto, now));
        }
        let average = lots.iter().map(|l| l.0 * l.1).sum::<f64>() / lots.iter().map(|l| l.0).sum::<f64>();
        f64::max(average * (1.0 - self.first / 100.0), high * (1.0 - self.trail / 100.0))
    }

    fn holdings(&self, now: usize) -> Holdings {
        let mut out = Holdings::default();
        if matches!(self.of, Of::Book | Of::Both) {
            let lots: Vec<(String, f64, f64)> = self.lots(now).into_iter().map(|l| (self.day(l.0), l.1, l.2)).collect();
            out = book(&lots.iter().map(|l| (l.0.as_str(), l.1, l.2)).collect::<Vec<_>>(), &self.day(self.trades[0].0));
        }
        if matches!(self.of, Of::Dhan | Of::Both) {
            let (qty, avg) = self.at_dhan(now);
            out.dhan = dhan(&self.day(now), qty, avg).dhan;
        }
        out
    }

    /// Where nobody could know, or a hair decides, or a paisa on a price of a few rupees: no test of anything.
    fn unfair(&self) -> bool {
        // Set between an event and the file's, or Dhan's, word of it.
        let between = |e: &Happened| self.set >= e.i && (self.set < e.file || matches!(self.of, Of::Dhan | Of::Both) && e.dhan.is_some_and(|d| self.set < d));
        let (level, close) = (|i: usize, upto: usize| self.plain(i, upto), |i: usize| self.raw[i]);
        self.events.iter().any(between) || self.raw.iter().any(|c| *c < 50.0) || (self.set..self.days.len()).any(|i| [i, i - usize::from(i > 0)].iter().any(|&u| (close(i) / level(i, u.max(self.trades[0].0)) - 1.0).abs() < 0.002))
    }
}

/// How often each thing was seen, so that a test that tests nothing is noticed.
#[derive(Debug, Default)]
struct Count {
    run: usize,
    under: usize,
    held: usize,
    under_on_hold: usize,
    settled_late: usize,
}

fn run(seed: u64, count: &mut Count) {
    let mut d = Dice(seed);
    let h = made(&mut d);
    if h.unfair() {
        return;
    }
    count.run += 1;
    let what = || format!("history {seed}: {h:?}");
    let since = h.day(h.since());
    let page = match h.of {
        // The splits of up to that day in it and nothing else: what a page knows.
        Of::Page => cents(h.filed(h.set).filter(|e| e.what == What::Split && e.i > h.trades[0].0).fold(h.trades[0].2, |p, e| p * e.f)),
        _ => 1.0,
    };
    let mut s = row(Trail { first: h.first, trail: h.trail, avg: page, since, terms: Some(h.day(h.set)), ..Trail::default() });
    let evening_of = |i: usize| evening(h.days[i]);
    by(&h.prices(h.set), &h.today(h.set), &h.holdings(h.set), evening_of(h.set), |w| begin(KEY, &mut s, None, w)).unwrap();
    let mut all: All = BTreeMap::from([(KEY.to_string(), s)]);
    let mut knows = h.raw[h.set] <= h.plain(h.set, h.set);
    let mut waiting: Vec<usize> = Vec::new();
    // The falls he has said were real; one he has not yet is `open`.
    let mut settled: Vec<usize> = Vec::new();
    let open = |settled: &[usize], i: usize| h.events.iter().any(|e| e.what == What::Crash && e.i > h.set && e.i <= i && !settled.contains(&e.i));
    for i in h.set..h.days.len() {
        let (prices, today, held) = (h.prices(i), h.today(i), h.holdings(i));
        if i > h.set {
            waiting.push(i);
            // The server off for an evening, with nothing else going on.
            let quiet = |i: usize| !h.trades.iter().any(|t| t.0 == i) && !h.events.iter().any(|e| i >= e.i && i <= e.file.max(e.dhan.unwrap_or(0)) + 1);
            if i + 1 < h.days.len() && quiet(i) && quiet(i + 1) && d.next() < 0.15 {
                continue;
            }
            let told = seen(&mut all, &prices, &today, &held, evening_of(i));
            let st = state(&all, &prices, &today, &held, evening_of(i));
            let notes: Vec<Note> = told.iter().flat_map(|x| x.notes.clone()).collect();
            assert!(notes.iter().all(|n| n.kind == "under" || n.kind == "check"), "{notes:?} on {} in {}", h.day(i), what());
            // The one hold that can keep a word back: a real fall nobody has settled.
            let crash = open(&settled, i);
            count.held += usize::from(st.odd.is_some());
            for n in notes.iter().filter(|n| n.kind == "under") {
                let Some(&j) = waiting.iter().find(|&&j| h.day(j) == n.day) else { panic!("a word of {} on {} in {}", n.day, h.day(i), what()) };
                assert!(h.raw[j] <= h.plain(j, j).max(h.plain(j, j - 1)), "said to be under on {}, and it is not: {n:?} in {}", h.day(j), what());
                count.under += 1;
                count.under_on_hold += usize::from(st.odd.is_some());
            }
            for &j in &waiting {
                let (before, now) = (h.raw[j] <= h.plain(j, j - 1), h.raw[j] <= h.plain(j, j));
                let said = notes.iter().any(|n| n.kind == "under" && n.day == h.day(j));
                if crash {
                    // He has been asked, and is told what it is when he answers.
                    assert!(h.events.iter().any(|e| e.what == What::Crash && i >= e.i), "{}", what());
                    knows = now;
                } else if before && now {
                    assert!(said || knows, "under on {} and nothing said, in {}", h.day(j), what());
                    assert!(!said || !knows || j == h.set + 1 || h.trades.iter().any(|t| t.0 + 1 >= j && t.0 <= j), "said twice on {} in {}", h.day(j), what());
                    knows = true;
                } else if !now {
                    knows = false;
                } else {
                    knows |= said;
                }
            }
            waiting.clear();
            if let Some(e) = h.events.iter().find(|e| e.i == i && matches!(e.what, What::Unrecorded | What::Crash)) {
                assert!(notes.iter().any(|n| n.kind == "check"), "no word of {e:?} in {}", what());
            }
            assert!(!h.events.iter().any(|e| e.i == i && e.what == What::Dividend) || !notes.iter().any(|n| n.kind == "check" && n.day == h.day(i)), "a dividend held for in {}", what());
            said(&mut all, &told);
            if st.odd.is_some() && d.next() < 0.3 {
                let o = st.odd.clone().unwrap();
                let e = h.events.iter().find(|e| h.days[e.i] == o.day).unwrap();
                count.settled_late += usize::from(e.file > i);
                settled.push(e.i);
                by(&prices, &today, &held, evening_of(i), |w| settle(KEY, all.get_mut(KEY).unwrap(), e.what == What::Crash, w));
            }
        }
        let st = state(&all, &prices, &today, &held, evening_of(i));
        let crash = open(&settled, i);
        let (level, plain) = (st.walk.unwrap().level, h.plain(i, i));
        assert!((level / plain - 1.0).abs() < 0.0015 || crash && level < plain, "{level} for {plain} on {} in {}", h.day(i), what());
        // The next morning, a split listed ahead for it: no word of anything.
        if i + 1 < h.days.len() {
            let morning = h.days[i + 1] * 86_400_000 + 9_000_000;
            let told = seen(&mut all, &prices, &today, &held, morning);
            // But the week's reminder of a hold.
            assert!(told.iter().flat_map(|x| &x.notes).all(|n| n.kind == "check" && n.level > 0.0), "{told:?} on the morning of {} in {}", h.day(i + 1), what());
        }
    }
}

#[test]
fn against_a_plain_reckoning() {
    let mut count = Count::default();
    let from: u64 = std::env::var("TRAIL_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    // `TRAIL_SEED` and `TRAIL_RUNS` for others, and more.
    let runs: u64 = std::env::var("TRAIL_RUNS").ok().and_then(|s| s.parse().ok()).unwrap_or(1000);
    for seed in from..from + runs {
        run(seed, &mut count);
    }
    println!("{count:?}");
    assert!(count.run > 300 && count.under > 100 && count.held > 300 && count.under_on_hold > 10 && count.settled_late > 10, "{count:?}");
}
