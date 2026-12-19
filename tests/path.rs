//! Acceptance table for the path grammar, over the public API only.

use bddkit_crate_json::PathErrorKind::{Ambiguous, NotFound, Syntax, Type};
use bddkit_crate_json::{PathErrorKind, path};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn doc() -> Value {
    json!({
        "accounts": [
            {"id": "a1", "currency": "usd", "price": "100.10", "n": 10, "ok": true, "tags": ["vip", "new"],
             "owner": {"id": 7}, "items": [{"sku": "X"}, {"sku": "Y"}],
             "at": "2026-12-01T10:00:00+02:00", "day": "2026-12-01T23:30:00-05:00", "name": "O'Neil"},
            {"id": "a2", "currency": "eur", "price": 5, "n": 10.0, "ok": false, "x": null,
             "owner": {"id": 8}, "items": [], "at": "2026-12-01T08:00:00Z", "day": "2026-12-02"},
            {"id": "a3", "currency": "eur", "n": 3, "owner": {"id": 9},
             "items": [{"sku": "X"}, {"sku": "X"}, {"sku": "Z"}], "at": "2026-12-01T09:00+02:00"},
            {"id": 42, "currency": "gbp", "price": "abc"}
        ],
        "ids": [{"id": 42}, {"id": "42"}, {"id": 7}],
        "list": [10, 20, 30],
        "matrix": [[1, 2], [3, 4]],
        "content.type": "json",
        "#": "hash",
        "s": "text",
        "o": {"k": {"deep": 1}},
        "ver": [{"v": 1.2, "t": "ab+c/=="}, {"v": 1.3, "t": "x"}],
        "txt": [{"s": "a]b"}, {"s": "a\"b"}, {"s": "x y"}, {"s": ""}, {"s": "O'Neil"}, {"s": "x'"}]
    })
}

fn read(path: &str) -> Result<Value, (PathErrorKind, String)> {
    let d = doc();
    path::read(&d, path)
        .cloned()
        .map_err(|e| (e.kind(), e.to_string()))
}

#[test]
fn reads_by_key_and_index_as_before() {
    let cases = [
        ("list[0]", json!(10)),
        ("list[2]", json!(30)),
        ("accounts[0].owner.id", json!(7)),
        ("accounts[1].items", json!([])),
        ("matrix[1][0]", json!(3)),
        ("root.list[1]", json!(20)),
        ("list[-1]", json!(30)),
        ("list[-3]", json!(10)),
        ("accounts[0].tags[-1]", json!("new")),
        ("['content.type']", json!("json")),
        ("['#']", json!("hash")),
        ("o['k'].deep", json!(1)),
        ("['o']['k']['deep']", json!(1)),
    ];
    for (p, want) in cases {
        assert_eq!(read(p), Ok(want), "{p}");
    }
}

#[test]
fn a_path_may_start_with_a_bracket_when_the_root_is_an_array() {
    let root = json!([{"currency": "usd", "id": "u"}, {"currency": "eur", "id": "e"}]);
    assert_eq!(path::read(&root, "[currency=usd].id").unwrap(), &json!("u"));
    assert_eq!(path::read(&root, "[-1].id").unwrap(), &json!("e"));
    assert_eq!(path::count(&root, "[currency=eur]"), Ok(1));
    assert_eq!(path::count(&root, ""), Ok(2));
}

#[test]
fn missing_things_are_not_found() {
    for p in [
        "nope",
        "list[9]",
        "list[-4]",
        "accounts[0].nope",
        "s.x",
        "o.k.deep.more",
    ] {
        let (kind, msg) = read(p).unwrap_err();
        assert_eq!(kind, NotFound, "{p}: {msg}");
    }
    assert_eq!(
        read("accounts[0].nope").unwrap_err().1,
        "path root.accounts[0].nope does not exist"
    );
}

#[test]
fn a_filter_picks_the_one_match_whatever_the_type_of_the_field() {
    let cases = [
        ("accounts[currency=usd].id", json!("a1")),
        ("accounts[currency = usd].id", json!("a1")),
        ("accounts[currency='usd'].id", json!("a1")),
        ("accounts[ currency = 'usd' ].id", json!("a1")),
        ("accounts[n=3].id", json!("a3")),
        ("accounts[ok=false].id", json!("a2")),
        ("accounts[x=null].id", json!("a2")),
        ("accounts[owner.id=9].id", json!("a3")),
        ("accounts[tags[0]=vip].id", json!("a1")),
        ("accounts[id=42].currency", json!("gbp")),
        ("ids[id=42].id", json!(42)),
        ("ids[id='42'].id", json!("42")),
        ("accounts[currency=usd][0].id", json!("a1")),
        ("accounts[currency=eur][-1].id", json!("a3")),
        ("accounts[currency=eur][1].id", json!("a3")),
        ("accounts[currency=eur][id=a3].n", json!(3)),
        ("accounts[currency=eur][n<5].id", json!("a3")),
        ("accounts[currency=eur][ok=false][0].id", json!("a2")),
        ("accounts[currency=usd].items[1].sku", json!("Y")),
    ];
    for (p, want) in cases {
        assert_eq!(read(p), Ok(want), "{p}");
    }
}

#[test]
fn numbers_compare_as_numbers_and_types_must_match_for_equality() {
    // `10` and `10.0` are the same number: two elements match.
    assert_eq!(read("accounts[n=10].id").unwrap_err().0, Ambiguous);
    let d = json!({"a": [{"v": 10}, {"v": 11.5}, {"v": 12345678901234567890u64}, {"v": 1e3}]});
    for (p, want) in [
        ("a[v=10.0]", json!({"v": 10})),
        ("a[v=1e1]", json!({"v": 10})),
        ("a[v=11.50]", json!({"v": 11.5})),
        (
            "a[v=12345678901234567890]",
            json!({"v": 12345678901234567890u64}),
        ),
        ("a[v=1000]", json!({"v": 1e3})),
    ] {
        assert_eq!(path::read(&d, p).unwrap(), &want, "{p}");
    }
    // 12345678901234567891 differs from ...890 although both round to one f64.
    assert_eq!(
        path::read(&d, "a[v=12345678901234567891]")
            .unwrap_err()
            .kind(),
        NotFound
    );
    // `007` is a string, not a number.
    assert_eq!(
        path::read(&json!([{"v": "007"}, {"v": 7}]), "[v=007]").unwrap(),
        &json!({"v": "007"})
    );
}

#[test]
fn zero_and_several_matches_are_distinct_errors_with_their_messages() {
    let (kind, msg) = read("accounts[currency=chf].id").unwrap_err();
    assert_eq!(kind, NotFound);
    assert_eq!(
        msg,
        "no element of accounts has currency=chf (found: usd, eur, eur, gbp)"
    );
    let (kind, msg) = read("accounts[currency=eur].id").unwrap_err();
    assert_eq!(kind, Ambiguous);
    assert_eq!(
        msg,
        "2 elements of accounts match currency=eur; narrow the filter or use an index"
    );
    let (kind, msg) = read("accounts[currency=usd][3].id").unwrap_err();
    assert_eq!(kind, NotFound, "{msg}");
    let (kind, _) = read("accounts[currency=eur][ok=true]").unwrap_err();
    assert_eq!(kind, NotFound);
    // The same text under another type is named.
    let d = json!({"a": [{"id": 1}, {"id": "42"}]});
    let e = path::read(&d, "a[id=42]").unwrap_err();
    assert_eq!(e.kind(), NotFound);
    assert!(
        e.to_string()
            .contains("element 1 has id as the string \"42\"; write [id='42']"),
        "{e}"
    );
    let e = path::read(&d, "a[id='1']").unwrap_err();
    assert!(
        e.to_string()
            .contains("element 0 has id as the number 1; write [id=1]"),
        "{e}"
    );
}

#[test]
fn quoted_and_unquoted_values() {
    let ok = [
        ("ver[v=1.2].t", json!("ab+c/==")),
        ("ver[t=ab+c/==].v", json!(1.2)),
        ("ver[t='ab+c/=='].v", json!(1.2)),
        ("txt[s='a]b'].s", json!("a]b")),
        ("txt[s='a\"b'].s", json!("a\"b")),
        ("txt[s='x y'].s", json!("x y")),
        ("txt[s=x y].s", json!("x y")),
        ("txt[s=''].s", json!("")),
        ("txt[s='O'Neil'].s", json!("O'Neil")),
        ("txt[s=O'Neil].s", json!("O'Neil")),
        ("txt[s='x'' ].s", json!("x'")),
        ("accounts[name='O'Neil'].id", json!("a1")),
    ];
    for (p, want) in ok {
        assert_eq!(read(p), Ok(want), "{p}");
    }
}

#[test]
fn syntax_errors_name_the_problem_and_the_position() {
    let cases: [(&str, &str); 19] = [
        (
            "accounts[abc]",
            "expected a comparison operator (=, !=, <, <=, >, >=) at position 12",
        ),
        (
            "accounts[]",
            "a bracket holds an index, a quoted key or a condition such as [name=value]; expected a comparison operator (=, !=, <, <=, >, >=) at position 9",
        ),
        (
            "accounts[currency=]",
            "empty value; write '' for an empty string (is a variable empty?) at position 18",
        ),
        (
            "accounts[currency=usd]x",
            "expected '.' or '[' after ']' at position 22",
        ),
        (
            "accounts[currency='usd'x]",
            "this text does not continue the path at position 23",
        ),
        (
            "accounts[currency='usd'  x]",
            "this text does not continue the path at position 23",
        ),
        ("accounts[currency='usd", "unclosed quote at position 18"),
        ("accounts[currency=usd", "unclosed bracket at position 21"),
        ("accounts[currency~usd]", "comparison operator"),
        (
            "accounts[=usd]",
            "expected a field name before the operator at position 9",
        ),
        ("accounts[foo(currency)=usd]", "unknown function foo()"),
        (
            "accounts[int(n)=x]",
            "the value \"x\" cannot be read by int()",
        ),
        (
            "accounts[datetime(at)='nope']",
            "the value \"nope\" cannot be read by datetime()",
        ),
        ("list[1]x", "expected '.' or '[' after ']' at position 7"),
        (
            "accounts[n < null]",
            "ordering (<, <=, >, >=) needs a number or a string",
        ),
        (
            "accounts[?(@.x==1)]",
            "a JSONPath filter ?() is not supported",
        ),
        ("accounts[ int (n)=1]", "are not allowed in an unquoted key"),
        ("accounts[int(n)", "unclosed bracket at position 15"),
        (
            "accounts[n<1e1000000001]",
            "the exponent of \"1e1000000001\" is out of range",
        ),
    ];
    for (p, needle) in cases {
        let e = path::validate(p).unwrap_err();
        assert_eq!(e.kind(), Syntax, "{p}: {e}");
        assert!(e.to_string().contains(needle), "{p}: {e}");
        // read reports the same syntax error without looking at the document.
        assert_eq!(path::read(&doc(), p).unwrap_err().kind(), Syntax, "{p}");
    }
    for p in [
        "a.b",
        "a[0].c",
        "[1]",
        "a[x=1][y='2'].z",
        "['a.b']",
        "root",
        "",
        "a[int(n) > 1].#",
        "a.#",
    ] {
        assert!(path::validate(p).is_ok(), "{p}");
    }
}

#[test]
fn not_equal_is_the_negation_of_equal() {
    let ids = |p: &str| -> Vec<Value> {
        path::select(&doc(), p)
            .unwrap()
            .into_iter()
            .cloned()
            .collect()
    };
    // a3 and gbp have no `price`/`x`; a missing field matches `!=`.
    assert_eq!(
        ids("accounts[currency!=eur].id"),
        vec![json!("a1"), json!(42)]
    );
    assert_eq!(
        ids("accounts[x!=null].id"),
        vec![json!("a1"), json!("a3"), json!(42)]
    );
    assert_eq!(ids("accounts[x=null].id"), vec![json!("a2")]);
    assert_eq!(
        ids("accounts[id!=42].id"),
        vec![json!("a1"), json!("a2"), json!("a3")]
    );
    assert_eq!(ids("accounts[nope!=1].id").len(), 4);
    assert_eq!(ids("accounts[nope=1].id").len(), 0);
}

#[test]
fn ordering_skips_missing_and_null_and_rejects_mixed_types() {
    let ids = |p: &str| -> Vec<Value> {
        path::select(&doc(), p)
            .unwrap()
            .into_iter()
            .cloned()
            .collect()
    };
    assert_eq!(ids("accounts[n>3].id"), vec![json!("a1"), json!("a2")]);
    assert_eq!(
        ids("accounts[n>=3].id"),
        vec![json!("a1"), json!("a2"), json!("a3")]
    );
    assert_eq!(ids("accounts[n<10].id"), vec![json!("a3")]);
    assert_eq!(
        ids("accounts[n <= 10].id"),
        vec![json!("a1"), json!("a2"), json!("a3")]
    );
    assert_eq!(
        ids("accounts[currency<'f'].id"),
        vec![json!("a2"), json!("a3")]
    );
    assert_eq!(ids("accounts[x<1].id"), Vec::<Value>::new());
    let e = path::select(&doc(), "accounts[price>3]").unwrap_err();
    assert_eq!(e.kind(), Type);
    assert!(e.to_string().contains("element 0"), "{e}");
    assert!(e.to_string().contains("decimal(price)"), "{e}");
}

#[test]
fn conversion_functions() {
    let ids = |p: &str| -> Vec<Value> {
        path::select(&doc(), p)
            .unwrap_or_else(|e| panic!("{p}: {e}"))
            .into_iter()
            .map(|n| n["id"].clone())
            .collect()
    };
    // The gbp element has an unreadable price; the first filter keeps it out of the second.
    assert_eq!(
        ids("accounts[currency!=gbp][decimal(price)=100.1]"),
        vec![json!("a1")]
    );
    assert_eq!(
        ids("accounts[currency!=gbp][decimal(price)='100.100']"),
        vec![json!("a1")]
    );
    assert_eq!(
        ids("accounts[currency!=gbp][decimal(price)<10]"),
        vec![json!("a2")]
    );
    assert_eq!(
        ids("accounts[float(n)=10][currency=usd]"),
        vec![json!("a1")]
    );
    assert_eq!(ids("accounts[currency=usd][int(n)=10]"), vec![json!("a1")]);
    assert_eq!(ids("ids[int(id)=42]"), vec![json!(42), json!("42")]);
    assert_eq!(ids("ids[string(id)='42']"), vec![json!(42), json!("42")]);
    assert_eq!(ids("ids[string(id)=42]"), vec![json!(42), json!("42")]);
    assert_eq!(ids("accounts[bool(ok)=true]"), vec![json!("a1")]);
    assert_eq!(ids("accounts[bool(ok) != true]").len(), 3);
    // 10:00+02:00 is 08:00Z; the third has no seconds.
    assert_eq!(
        ids("accounts[datetime(at)=2026-12-01T08:00:00Z]"),
        vec![json!("a1"), json!("a2")]
    );
    assert_eq!(
        ids("accounts[datetime(at) <= '2026-12-01T07:30:00Z']"),
        vec![json!("a3")]
    );
    assert_eq!(
        ids("accounts[datetime(at)<'2026-12-02'][currency=eur]").len(),
        2
    );
    assert_eq!(ids("accounts[date(day)='2026-12-01']"), vec![json!("a1")]);
    assert_eq!(ids("accounts[date(day)>'2026-12-01']"), vec![json!("a2")]);
}

#[test]
fn conversion_errors_name_the_element() {
    let cases: [(&str, PathErrorKind, &str); 12] = [
        (
            "accounts[int(price)=1]",
            Type,
            "element 0: price: \"100.10\" cannot be read by int()",
        ),
        ("accounts[decimal(price)=1]", Type, "element 3"),
        ("accounts[bool(n)=true]", Type, "element 0"),
        (
            "accounts[datetime(day)='2026-12-01T00:00:00Z']",
            Type,
            "element 1",
        ),
        ("accounts[int(n)=1.5]", Syntax, "int"),
        ("accounts[bool(ok)=yes]", Syntax, "bool"),
        ("accounts[date(day)='2026-12-01T10:00:00Z']", Syntax, "date"),
        ("accounts[float(n)=NaN]", Syntax, "float"),
        ("accounts[decimal(n)=inf]", Syntax, "decimal"),
        ("accounts[decimal(n)=1,5]", Syntax, "decimal"),
        ("accounts[int(n)=0x10]", Syntax, "int"),
        ("accounts[int(n)=3]", Type, "element 1"),
    ];
    for (p, kind, needle) in cases {
        let d = doc();
        let e = path::select(&d, p).unwrap_err();
        assert_eq!(e.kind(), kind, "{p}: {e}");
        assert!(e.to_string().contains(needle), "{p}: {e}");
    }
}

#[test]
fn datetime_forms_and_date_in_the_value_s_own_offset() {
    let d = json!([
        {"t": "2026-12-01T10:00+02:00"}, {"t": "2026-12-01T10:00:00+0200"},
        {"t": "2026-12-01T08:00:00Z"}, {"t": "2026-12-01T08:00:00+00:00[Europe/Paris]"}
    ]);
    assert_eq!(
        path::select(&d, "[datetime(t)='2026-12-01T08:00:00Z']")
            .unwrap()
            .len(),
        4
    );
    assert!(
        path::select(
            &json!([{"t": "2026-12-01T08:00:00"}]),
            "[datetime(t)='2026-12-01']"
        )
        .is_err()
    );
    let d = json!([{"t": "2026-12-01T23:30:00-05:00"}, {"t": "2026-12-02T04:30:00Z"}, {"t": "2026-12-01"}, {"t": "2026-12-01T01:00:00"}]);
    assert_eq!(path::select(&d, "[date(t)=2026-12-01]").unwrap().len(), 3);
    assert_eq!(path::select(&d, "[date(t)=2026-12-02]").unwrap().len(), 1);
}

#[test]
fn huge_exponents_answer_at_once_and_junk_is_rejected() {
    let d = json!([{"v": "1e-1000000000"}, {"v": "1e1000000000"}, {"v": "0.5"}]);
    let started = Instant::now();
    for p in [
        "[decimal(v)=1e-1000000000]",
        "[decimal(v)='1e1000000000']",
        "[decimal(v)>1e999999999]",
        "[decimal(v)<1e-999999999]",
    ] {
        assert_eq!(path::select(&d, p).unwrap().len(), 1, "{p}");
    }
    assert!(path::select(&d, "[decimal(v)=1e1000000001]").is_err());
    assert!(path::select(&d, "[int(v)=1]").is_err());
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    for bad in ["NaN", "inf", "1,5", " 1", "0x1f", "+1", "1e", "--1"] {
        let d = json!([{ "v": bad }]);
        let e = path::select(&d, "[decimal(v)=1]").unwrap_err();
        assert_eq!(e.kind(), Type, "{bad}");
    }
    let big = json!([{"v": "123456789012345678901234567890"}]);
    assert_eq!(
        path::select(&big, "[int(v)=123456789012345678901234567890]")
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        path::select(&big, "[int(v)>123456789012345678901234567889]")
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn counts_after_a_key_an_index_a_filter_an_empty_selection_and_a_non_array() {
    let d = doc();
    assert_eq!(path::count(&d, "accounts"), Ok(4));
    assert_eq!(path::count(&d, "accounts.#"), Ok(4));
    assert_eq!(path::count(&d, "matrix[1]"), Ok(2));
    assert_eq!(path::count(&d, "accounts[currency=eur]"), Ok(2));
    assert_eq!(path::count(&d, "accounts[currency=eur].#"), Ok(2));
    assert_eq!(path::count(&d, "accounts[currency=chf]"), Ok(0));
    assert_eq!(path::count(&d, "accounts[currency=eur][id=a2]"), Ok(1));
    assert_eq!(
        path::count(&d, "accounts[currency=eur][5]")
            .unwrap_err()
            .kind(),
        NotFound
    );
    assert_eq!(
        path::count(&d, "accounts[currency=eur].id")
            .unwrap_err()
            .kind(),
        Ambiguous
    );
    let e = path::count(&d, "o").unwrap_err();
    assert_eq!(e.kind(), Type, "{e}");
    assert_eq!(path::count(&d, "s").unwrap_err().kind(), Type);
    assert_eq!(path::count(&d, "nope").unwrap_err().kind(), NotFound);
    assert_eq!(path::count(&d, "accounts[0]").unwrap_err().kind(), Type);
    // A key literally named # is written in quotes.
    assert_eq!(path::count(&d, "['#']").unwrap_err().kind(), Type);
    // A path that ends in `#` names a number, not a node.
    let e = path::read(&d, "accounts.#").unwrap_err();
    assert_eq!(e.kind(), Type);
    assert!(e.to_string().contains("count"), "{e}");
    assert_eq!(path::select(&d, "accounts.#").unwrap_err().kind(), Type);
    assert_eq!(path::validate("accounts.#.id").unwrap_err().kind(), Syntax);
}

#[test]
fn hash_and_nested_filters_work_inside_a_condition() {
    let d = doc();
    let ids = |p: &str| -> Vec<Value> {
        path::select(&d, p)
            .unwrap_or_else(|e| panic!("{p}: {e}"))
            .into_iter()
            .map(|n| n["id"].clone())
            .collect()
    };
    assert_eq!(ids("accounts[items.# > 2]"), vec![json!("a3")]);
    assert_eq!(ids("accounts[items.# = 0]"), vec![json!("a2")]);
    assert_eq!(
        ids("accounts[items[sku=X].# > 0]"),
        vec![json!("a1"), json!("a3")]
    );
    assert_eq!(ids("accounts[items[sku=X].# = 2]"), vec![json!("a3")]);
    assert_eq!(path::count(&d, "accounts[items[sku=X].# > 0]"), Ok(2));
    assert_eq!(path::count(&d, "accounts[items[sku=X].# > 0].#"), Ok(2));
    // elements without the array do not match; a non-array operand is an error
    assert_eq!(ids("accounts[items.# >= 0]").len(), 3);
    let bad = json!([{"items": "x"}]);
    assert_eq!(
        path::select(&bad, "[items.# > 0]").unwrap_err().kind(),
        Type
    );
    assert_eq!(
        path::select(&d, "accounts[int(items.#)=2]").unwrap().len(),
        1
    );
    // an operand that selects several nodes in one element is ambiguous
    assert_eq!(
        path::select(&d, "accounts[items[sku=X].sku=X]")
            .unwrap_err()
            .kind(),
        Ambiguous
    );
}

#[test]
fn a_field_after_a_selection_maps_over_it_and_drops_what_lacks_it() {
    let d = doc();
    let got: Vec<_> = path::select(&d, "accounts[currency=eur].price")
        .unwrap()
        .into_iter()
        .cloned()
        .collect();
    assert_eq!(got, vec![json!(5)]);
    let got: Vec<_> = path::select(&d, "accounts[currency=eur].owner.id")
        .unwrap()
        .into_iter()
        .cloned()
        .collect();
    assert_eq!(got, vec![json!(8), json!(9)]);
    let got = path::select(&d, "accounts[currency=eur].items[0]").unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(
        path::select(&d, "accounts[currency=eur].nope")
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        path::read(&d, "accounts[currency=eur].nope")
            .unwrap_err()
            .kind(),
        NotFound
    );
    // Fields of several elements are ambiguous; of exactly one element they are that node.
    let kind = |p: &str| path::count(&d, p).unwrap_err().kind();
    assert_eq!(kind("accounts[currency=eur].items.#"), Ambiguous);
    assert_eq!(path::count(&d, "accounts[currency=usd].items"), Ok(2));
    assert_eq!(
        path::count(&d, "accounts[currency=usd].items[sku=X]"),
        Ok(1)
    );
    assert_eq!(kind("accounts[currency=chf].items"), NotFound);
    let one = path::read(&d, "accounts[currency=usd].items[sku=X].sku");
    assert_eq!(one.unwrap(), &json!("X"));
    let none = path::select(&d, "accounts[currency=chf].items[sku=X]");
    assert_eq!(none.unwrap().len(), 0);
}

#[test]
fn filters_need_an_array() {
    let d = doc();
    for p in ["o[k=1]", "s[x=1]", "accounts[0][x=1]"] {
        assert_eq!(path::select(&d, p).unwrap_err().kind(), Type, "{p}");
    }
    assert_eq!(path::select(&d, "nope[x=1]").unwrap().len(), 0);
}

#[test]
fn select_returns_zero_one_or_many_nodes() {
    let d = doc();
    assert_eq!(path::select(&d, "list").unwrap(), vec![&d["list"]]);
    assert_eq!(path::select(&d, "nope").unwrap().len(), 0);
    assert_eq!(path::select(&d, "accounts[currency=eur]").unwrap().len(), 2);
    assert_eq!(path::select(&d, "").unwrap(), vec![&d]);
}

#[test]
fn deep_nesting_is_refused_instead_of_overflowing_the_stack() {
    let p = format!("a{}", "[a".repeat(5000));
    assert_eq!(path::validate(&p).unwrap_err().kind(), Syntax);
}

#[test]
fn element_numbers_count_within_the_selection_that_was_narrowed() {
    let d = json!({"a": [{"x": 2}, {"x": 1, "y": 5}, {"x": 1, "y": "7"}]});
    // The first filter counts from the array.
    let e = path::select(&d, "a[y>6]").unwrap_err();
    assert!(
        e.to_string()
            .starts_with("element 2: cannot order y = \"7\""),
        "{e}"
    );
    // After a filter the number counts from its matches, and the message says so.
    let e = path::select(&d, "a[x=1][y>6]").unwrap_err();
    assert!(
        e.to_string()
            .starts_with("element 1 of a[x=1]: cannot order y = \"7\""),
        "{e}"
    );
}

#[test]
fn the_found_list_keeps_big_values_whole_and_names_a_null_hint_plainly() {
    let d = json!({"q": [{"s": null, "o": {"k": "a very long value that must not flood the message"}}]});
    let e = path::read(&d, "q[o='x']").unwrap_err().to_string();
    assert!(
        e.contains("(found: {\"k\":\"a very long value that must not flood the message\"})"),
        "{e}"
    );
    let e = path::read(&d, "q[s='null']").unwrap_err().to_string();
    assert!(
        e.ends_with("; element 0 has s as null; write [s=null]"),
        "{e}"
    );
}

#[test]
fn a_quoted_value_holds_dots_and_other_special_characters() {
    let d = json!({"f": [{"n": "a.b"}, {"n": "c=d"}, {"n": "e[0]"}]});
    for (p, want) in [
        ("f[n='a.b'].n", "a.b"),
        ("f[n='c=d'].n", "c=d"),
        ("f[n='e[0]'].n", "e[0]"),
        ("f[n=a.b].n", "a.b"),
    ] {
        assert_eq!(path::read(&d, p).unwrap(), &json!(want), "{p}");
    }
}

#[test]
fn a_datetime_value_without_an_offset_is_a_type_error_naming_the_element() {
    let d = json!([{"t": "2026-12-01T08:00:00Z"}, {"t": "2026-12-01T08:00:00"}]);
    let e = path::select(&d, "[datetime(t)='2026-12-01T08:00:00Z']").unwrap_err();
    assert_eq!(e.kind(), Type);
    assert!(e.to_string().starts_with("element 1: t: "), "{e}");
}

#[test]
fn ends_in_count_is_true_only_for_a_whole_trailing_hash_segment() {
    for p in ["#", "a.#", "a[x=1].#", "a.b.#", "root.#", "a . # "] {
        assert!(path::ends_in_count(p), "{p}");
    }
    for p in ["a", "a.c#", "a.['#']", "['#']", "a.#.b", "a[", ""] {
        assert!(!path::ends_in_count(p), "{p}");
    }
}

#[test]
fn ends_in_count_agrees_with_count_on_a_trailing_dot() {
    assert_eq!(
        path::ends_in_count("a.#."),
        path::count(&json!({"a": [1]}), "a.#.").is_ok()
    );
}

#[test]
fn a_value_in_an_error_is_never_cut_so_the_host_can_mask_it() {
    let token = "eyJhbGciOiJIUzI1NiJ9.0123456789abcdefghijklmnopqrstuvwxyz.signature";
    let d = json!({"a": [{"t": token, "n": 1}]});
    for p in ["a[int(t)=1]", "a[t<5]"] {
        let e = path::read(&d, p).unwrap_err().to_string();
        assert!(e.contains(token), "{e}");
    }
}
