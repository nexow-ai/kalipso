//! Unit tests for `src/footer/market.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;

#[test]
fn quotes_come_in_the_footers_order_with_yahoos_decimals_and_sessions() {
    let meta = |price: f64, change: f64, hint: u64| {
        serde_json::json!([{ "meta": {
            "regularMarketPrice": price,
            "regularMarketChangePercent": change,
            "priceHint": hint,
            "currentTradingPeriod": { "regular": { "start": 100, "end": 200 } },
        }}])
    };
    let json = serde_json::json!({ "spark": { "result": [
        { "symbol": "EURUSD=X", "response": meta(1.085, -0.4231, 4) },
        { "symbol": "^GSPC", "response": meta(7258.07, 0.014, 2) },
        { "symbol": "BTC-USD", "response": [{ "meta": {} }] },
        { "symbol": "ETH-USD", "response": [{ "meta": { "regularMarketPrice": "1" } }] },
        { "symbol": "NOPE", "response": meta(1.0, 1.0, 2) },
    ]}});
    let quotes = parse(&json, 150, D1);
    let got: Vec<_> = (quotes.iter())
        .map(|q| (q.label, q.price_text(), q.change_text(), q.open))
        .collect();
    assert_eq!(
        got,
        [
            ("SP500", "7,258.07".into(), "▲0.01%".into(), true),
            ("EUR", "1.0850".into(), "▼0.42%".into(), true),
        ],
        "BTC and ETH have no price, and NOPE isn't in the footer"
    );
    assert!(
        parse(&json, 200, D1).iter().all(|q| !q.open),
        "the session is over"
    );
    assert!(
        parse(&json, 99, D1).iter().all(|q| !q.open),
        "not started yet"
    );
    for garbage in [
        serde_json::json!({ "finance": { "error": {} } }),
        serde_json::json!(null),
        serde_json::json!({ "spark": { "result": "no" } }),
    ] {
        assert!(parse(&garbage, 0, D1).is_empty());
    }
}

#[test]
fn prices_group_thousands_and_changes_point_their_way() {
    let text = |price, decimals| {
        let mut q = quote("BTC", price, 0.0);
        q.decimals = decimals;
        q.price_text()
    };
    assert_eq!(text(48111.61, 2), "48,111.61");
    assert_eq!(text(1234567.8, 2), "1,234,567.80");
    assert_eq!(
        text(999.999, 2),
        "1,000.00",
        "rounding carries into a new group"
    );
    assert_eq!(text(0.6579, 4), "0.6579");
    assert_eq!(text(161.0, 0), "161");
    assert_eq!(text(-1234.5, 1), "-1,234.5");
    assert_eq!(text(-0.001, 2), "0.00", "no -0.00");
    assert_eq!(text(-0.4, 0), "0", "no -0");

    let change = |change| quote("BTC", 1.0, change).change_text();
    assert_eq!(change(3.9512), "▲3.95%");
    assert_eq!(change(-2.986), "▼2.99%");
    assert_eq!(change(0.004), "0.00%");
    assert_eq!(change(-0.004), "0.00%", "no ▼0.00%");
    assert_eq!(
        quote("VIX", 1.0, 0.0).url(),
        "https://finance.yahoo.com/quote/%5EVIX"
    );
    assert_eq!(
        quote("JPY", 1.0, 0.0).url(),
        "https://finance.yahoo.com/quote/JPY%3DX"
    );
}

#[test]
fn changes_reach_back_to_the_last_close_before_their_timeframe() {
    let h1 = (TIMEFRAMES.iter()).position(|t| t.0 == "H1").unwrap();
    let series = |times: &[u64], closes: Value| {
        serde_json::json!([{
            "meta": { "regularMarketPrice": 110.0, "regularMarketChangePercent": 1.5 },
            "timestamp": times,
            "indicators": { "quote": [{ "close": closes }] },
        }])
    };
    // An hour before 10000 is 6400: 6300 has no close, so 6000's counts.
    let btc = series(
        &[5000, 6000, 6300, 6500, 9900],
        serde_json::json!([90.0, 100.0, null, 120.0, 110.0]),
    );
    let sol = series(&[7000, 9900], serde_json::json!([100.0, 110.0]));
    let json = serde_json::json!({ "spark": { "result": [
        { "symbol": "BTC-USD", "response": btc },
        { "symbol": "SOL-USD", "response": sol },
    ]}});
    let changes = |timeframe| {
        (parse(&json, 10_000, timeframe).iter())
            .map(|q| (q.label, q.change_text()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        changes(h1),
        [("BTC", "▲10.00%".to_owned())],
        "SOL has no price an hour back"
    );
    assert_eq!(
        changes(D1),
        [("BTC", "▲1.50%".to_owned()), ("SOL", "▲1.50%".to_owned())],
        "D1's is Yahoo's change since the last close"
    );
    assert_eq!(
        parse(&json, 10_000, h1)[0].chart,
        [
            (6000.0, 100.0),
            (6500.0, 120.0),
            (9900.0, 110.0),
            (10_000.0, 110.0)
        ],
        "from the close the change is from, to now's price"
    );
    assert_eq!(
        parse(&json, 10_000, D1)[1].chart,
        [(7000.0, 100.0), (9900.0, 110.0), (10_000.0, 110.0)],
        "all of D1's"
    );
}

#[test]
fn every_quote_has_a_category_and_every_category_quotes() {
    for (label, _, _, category) in SYMBOLS {
        assert!(
            CATEGORIES[ALL + 1..].contains(&category),
            "{label}: {category}"
        );
    }
    for category in &CATEGORIES[ALL + 1..] {
        assert!(
            SYMBOLS.iter().any(|symbol| symbol.3 == *category),
            "{category}"
        );
    }
}

#[test]
fn a_change_under_half_a_hundredth_of_a_percent_is_flat() {
    let btc = |change| quote("BTC", 1.0, change);
    assert_eq!(btc(0.0051).direction(), 1);
    assert_eq!(btc(0.0049).direction(), 0);
    assert_eq!(btc(0.0).direction(), 0);
    assert_eq!(btc(-0.0049).direction(), 0);
    assert_eq!(btc(-0.0051).direction(), -1);
    assert_eq!(btc(0.0051).change_text(), "▲0.01%");
    assert_eq!(btc(-0.0051).change_text(), "▼0.01%");
    assert_eq!(
        btc(1234.567).change_text(),
        "▲1234.57%",
        "changes aren't grouped"
    );
    assert_eq!(btc(-100.0).change_text(), "▼100.00%");
    assert_eq!(btc(f64::NAN).direction(), 0, "no number points nowhere");
    assert_eq!(btc(f64::NAN).change_text(), "0.00%");
}

#[test]
fn any_price_is_shown_with_the_quotes_own_decimals() {
    let with = |decimals, price: f64| {
        let mut q = quote("SP500", 1.0, 0.0);
        q.decimals = decimals;
        q.format(price)
    };
    assert_eq!(with(2, 100.0), "100.00", "three digits need no comma");
    assert_eq!(with(0, 1000.0), "1,000");
    assert_eq!(with(0, -1_234_567.0), "-1,234,567");
    assert_eq!(with(2, -999.999), "-1,000.00", "a negative carries too");
    assert_eq!(with(6, 0.000123), "0.000123");
    assert_eq!(with(4, 5.0), "5.0000");
    assert_eq!(
        with(2, 1e15),
        "1,000,000,000,000,000.00",
        "huge prices are grouped all the way"
    );
    assert_eq!(
        quote("SP500", 7258.07, 0.0).format(1.5),
        "1.50",
        "format shows the price it's given, not the quote's"
    );
}

#[test]
fn odd_answers_leave_quotes_out_or_fall_back_to_defaults() {
    let base = serde_json::json!({
        "regularMarketPrice": 10.0,
        "regularMarketChangePercent": 1.0,
        "currentTradingPeriod": { "regular": { "start": 100, "end": 200 } },
    });
    let with = |change: &dyn Fn(&mut Value)| {
        let mut meta = base.clone();
        change(&mut meta);
        serde_json::json!([{ "meta": meta }])
    };
    let unset = |key: &'static str| {
        move |meta: &mut Value| {
            meta.as_object_mut().unwrap().remove(key);
        }
    };
    let json = serde_json::json!({ "spark": { "result": [
        { "symbol": "^GSPC", "response": with(&|_| {}) },
        { "symbol": "^IXIC", "response": with(&|m| m["priceHint"] = 9.into()) },
        { "symbol": "^DJI", "response": with(&|m| m["priceHint"] = "4".into()) },
        { "symbol": "^RUT", "response": with(&unset("currentTradingPeriod")) },
        { "symbol": "^GSPTSE", "response": with(&|m| m["currentTradingPeriod"]["regular"] = serde_json::json!({ "start": 100 })) },
        { "symbol": "^BVSP", "response": with(&unset("regularMarketChangePercent")) },
        { "symbol": "^GDAXI", "response": with(&|m| m["regularMarketChangePercent"] = Value::Null) },
        { "symbol": "^STOXX50E", "response": [] },
        { "symbol": "^FTSE" },
        { "symbol": "^FCHI", "response": with(&|m| m["regularMarketPrice"] = Value::Null) },
        { "symbol": "^IBEX", "response": with(&|m| m["regularMarketPrice"] = 1e300.into()) },
        { "symbol": "^N225", "response": with(&|m| m["regularMarketPrice"] = 1.0.into()) },
        { "symbol": "^N225", "response": with(&|m| m["regularMarketPrice"] = 2.0.into()) },
    ]}});
    let got: Vec<_> = (parse(&json, 500, D1).iter())
        .map(|q| (q.label, q.decimals, q.open, q.price))
        .collect();
    assert_eq!(
        got,
        [
            ("SP500", 2, false, 10.0),
            ("NASDAQ", 6, false, 10.0),
            ("DOW", 2, false, 10.0),
            ("RUT", 2, true, 10.0),
            ("TSX", 2, true, 10.0),
            ("IBEX", 2, false, 1e300),
            ("NIKKEI", 2, false, 1.0),
        ],
        "no hint is 2 decimals and at most 6; with no session end it counts as open; \
         no change or no price leaves a quote out; the first of a symbol wins"
    );
}

#[test]
fn the_bars_a_change_starts_from_must_be_whole_times_and_real_prices() {
    let h1 = (TIMEFRAMES.iter()).position(|t| t.0 == "H1").unwrap();
    let series = |times: Value, closes: Value| {
        serde_json::json!([{
            "meta": { "regularMarketPrice": 110.0, "regularMarketChangePercent": 2.0 },
            "timestamp": times,
            "indicators": { "quote": [{ "close": closes }] },
        }])
    };
    let json = serde_json::json!({ "spark": { "result": [
        // An hour before 10000 is 6400, which counts itself.
        { "symbol": "BTC-USD", "response": series(serde_json::json!([6400, 9000]), serde_json::json!([100.0, 105.0])) },
        // A close of zero gives no change.
        { "symbol": "ETH-USD", "response": series(serde_json::json!([6000, 9000]), serde_json::json!([0.0, 50.0])) },
        // A time that isn't whole, or a close that isn't a number, drops its bar.
        { "symbol": "SOL-USD", "response": series(serde_json::json!([6000.5, 6100, 6200]), serde_json::json!([90.0, 100.0, "1"])) },
        // More times than closes: the extra times have no bar.
        { "symbol": "XRP-USD", "response": series(serde_json::json!([6000, 7000, 8000]), serde_json::json!([100.0])) },
        // No times at all.
        { "symbol": "DOGE-USD", "response": [{ "meta": { "regularMarketPrice": 110.0, "regularMarketChangePercent": 2.0 } }] },
    ]}});
    let h1_quotes = parse(&json, 10_000, h1);
    let got: Vec<_> = (h1_quotes.iter())
        .map(|q| (q.label, q.change_text(), q.chart.clone()))
        .collect();
    assert_eq!(
        got,
        [
            (
                "BTC",
                "▲10.00%".to_owned(),
                vec![(6400.0, 100.0), (9000.0, 105.0), (10_000.0, 110.0)]
            ),
            (
                "SOL",
                "▲10.00%".to_owned(),
                vec![(6100.0, 100.0), (10_000.0, 110.0)]
            ),
            (
                "XRP",
                "▲10.00%".to_owned(),
                vec![(6000.0, 100.0), (10_000.0, 110.0)]
            ),
        ]
    );
    let d1: Vec<_> = (parse(&json, 10_000, D1).iter())
        .map(|q| (q.label, q.change_text()))
        .collect();
    assert_eq!(
        d1,
        ["BTC", "ETH", "SOL", "XRP", "DOGE"].map(|label| (label, "▲2.00%".to_owned())),
        "D1 needs no bars"
    );
    let doge = parse(&json, 10_000, D1).pop().unwrap();
    assert_eq!(
        doge.chart,
        [(10_000.0, 110.0)],
        "with no bars, the chart is now's price"
    );
    assert!(
        parse(&json, 1000, h1).is_empty(),
        "an hour before 1000 is before every bar"
    );
}

#[test]
fn every_label_and_symbol_is_listed_once() {
    let mut labels = std::collections::HashSet::new();
    let mut symbols = std::collections::HashSet::new();
    for (label, symbol, name, _) in SYMBOLS {
        assert!(labels.insert(label), "{label} twice");
        assert!(
            symbols.insert(symbol),
            "{symbol} twice, so only one would show"
        );
        assert!(!name.is_empty(), "{label} has a name");
    }
    assert_eq!(CATEGORIES[ALL], "All");
}

#[test]
fn every_timeframe_fetches_prices_from_further_back_than_it_reaches() {
    assert_eq!(TIMEFRAMES[D1].0, "D1");
    for (index, (label, back, query)) in TIMEFRAMES.iter().enumerate() {
        assert_eq!(
            *back == 0,
            index == D1,
            "{label}: only D1 uses Yahoo's own change"
        );
        let range = (query.split('&'))
            .find_map(|part| part.strip_prefix("range="))
            .unwrap_or_else(|| panic!("{label} has a range"));
        let digits = range.trim_end_matches(char::is_alphabetic);
        let count: u64 = digits.parse().unwrap();
        // The shortest month, so a range of months is never overrated.
        let unit = match &range[digits.len()..] {
            "d" => DAY,
            "mo" => 28 * DAY,
            "y" => 365 * DAY,
            unit => panic!("{label}: unknown unit {unit}"),
        };
        assert!(
            count * unit > *back,
            "{label}: {range} must hold a price from before its start"
        );
    }
}

#[test]
fn urls_escape_only_carets_and_equals_signs() {
    let url = |label| quote(label, 1.0, 0.0).url();
    assert_eq!(url("GOLD"), "https://finance.yahoo.com/quote/GC%3DF");
    assert_eq!(url("SSE"), "https://finance.yahoo.com/quote/000001.SS");
    assert_eq!(url("DXY"), "https://finance.yahoo.com/quote/DX-Y.NYB");
    assert_eq!(url("BTC"), "https://finance.yahoo.com/quote/BTC-USD");
}
