use super::date;
use super::functions::FUNCTIONS;
use super::*;

#[test]
fn polish_numbers_whole_readings_keep_sixteen_digits_in_formulas() {
    let s = sheet(&[
        ("A1", "=DECIMAL(1000000000000000,2)"),
        ("A2", "=9007199254740991"),
        ("A3", "=-1234567890123456"),
        ("A4", "=TEXT(1000000000000000,\"General\")"),
        ("A5", "=LEN(1000000000000000)"),
        ("A6", "=0.1+0.2"),
        ("A7", "=-0"),
        ("A8", "=1e-10"),
        ("A9", "=1e16"),
    ]);
    let c = calc(&s);
    for (cell, expected) in [
        ("A1", "32768"),
        ("A2", "9007199254740991"),
        ("A3", "-1234567890123456"),
        ("A4", "1000000000000000"),
        ("A5", "16"),
        ("A6", "0.3"),
        ("A7", "0"),
        ("A8", "1E-10"),
    ] {
        assert_eq!(c.display(&s, pos(cell)), expected, "{cell}");
    }
    assert!(c.display(&s, pos("A9")).contains('E'));
}

/// Noon on Monday, 21 December 2026.
fn now() -> f64 {
    date::serial(2026, 12, 21) + 0.5
}

fn pos(a1: &str) -> Pos {
    parse::references(&format!("={a1}"))[0].0.rect().min
}

fn rect(a1: &str) -> Rect {
    parse::references(&format!("={a1}"))[0].0.rect()
}

fn sheet(cells: &[(&str, &str)]) -> Sheet {
    let mut s = Sheet::default();
    for (p, input) in cells {
        s.enter(pos(p), input);
    }
    s
}

fn calc(s: &Sheet) -> Calc {
    let mut c = Calc::default();
    c.run(s, now());
    c
}

fn shown(s: &Sheet, p: &str) -> String {
    calc(s).display(s, pos(p))
}

/// What a formula shows on its own, or beside a small table of data.
fn show(formula: &str) -> String {
    let s = sheet(&[
        ("A1", "Fruit"),
        ("B1", "Qty"),
        ("C1", "Price"),
        ("A2", "Apple"),
        ("B2", "3"),
        ("C2", "1.5"),
        ("A3", "Pear"),
        ("B3", "10"),
        ("C3", "2"),
        ("A4", "Apricot"),
        ("B4", "7"),
        ("C4", "0.25"),
        ("A5", "Plum"),
        ("C5", "4"),
        ("Z1", formula),
    ]);
    shown(&s, "Z1")
}

fn check(cases: &[(&str, &str)]) {
    let wrong: Vec<_> = cases
        .iter()
        .map(|(f, want)| (*f, *want, show(f)))
        .filter(|(_, want, got)| want != got)
        .collect();
    assert!(wrong.is_empty(), "(formula, expected, got): {wrong:#?}");
}

#[test]
fn spill_engine_follows_values_shrinks_and_refuses_invalid_claims() {
    for (cells, want) in [
        (
            vec![
                ("A1", "=B2"),
                ("A2", "=SEQUENCE(1,2+D2)"),
                ("B1", "=SEQUENCE(2)"),
                ("D1", "=SEQUENCE(2)"),
            ],
            "2",
        ),
        (
            vec![
                ("A1", "=SEQUENCE(4-C2,1,B2+1)"),
                ("B1", "=SORT(VSTACK(A4,99,100))"),
                ("C1", "=SEQUENCE(2)"),
            ],
            "101",
        ),
        (
            vec![("A1", "=SEQUENCE(B2)"), ("B1", "=SEQUENCE(2)+A2")],
            "#CIRC!",
        ),
        (
            vec![("A1", "=SEQUENCE(1+B2)"), ("B1", "=SEQUENCE(3-A2)")],
            "#CIRC!",
        ),
    ] {
        assert_eq!(shown(&sheet(&cells), "A1"), want, "{cells:?}");
    }
    let mut s = sheet(&[
        ("A1", "=UNIQUE(A2:A3)"),
        ("A3", "Pear"),
        ("B1", "=A1:A3"),
        ("C1", "=COUNTA(B2:B3)"),
        ("D1", "=COUNTA(A2:A3)"),
    ]);
    assert_eq!(shown(&s, "B3"), "Pear");
    assert_eq!(shown(&s, "A1"), "#CIRC!");
    assert_eq!(shown(&s, "C1"), "1");
    assert_eq!(shown(&s, "D1"), "1");
    s.enter(pos("C1"), "");
    assert_eq!(shown(&s, "A1"), "#CIRC!");
    let mut s = sheet(&[("A17", "=SEQUENCE(1,7)"), ("H1", "=1+1")]);
    s.enter(pos("A1"), "=IF(G2=\"\",\"\",SEQUENCE(1,7,G2+1))");
    s.fill(rect("A1"), rect("A2:A16"));
    let c = calc(&s);
    assert_eq!(c.value(pos("A1")), Value::Num(113.0));
    assert_eq!(c.value(pos("H1")), Value::Num(2.0));
    let mut c = Calc::default();
    c.tables(&[rect("A1:C3")]);
    c.run(&sheet(&[("B2", "=SEQUENCE(3)")]), now());
    let message = "This result needs 4 rows in this table.";
    assert_eq!(c.issue(pos("B2")), Some(message));
}

#[test]
fn fx2_conditional_totals_reject_mismatched_targets() {
    for name in ["SUMIFS", "AVERAGEIFS", "MINIFS", "MAXIFS"] {
        for (target, criteria, condition) in [
            ("C2", "B2:B4", ">0"),
            ("C2:C5", "B2:B4", ">0"),
            ("C2:D2", "B2:B3", ">0"),
            ("C2:C3", "B2:B4", "<0"),
        ] {
            let formula = format!("={name}({target},{criteria},\"{condition}\")");
            assert_eq!(show(&formula), "#VALUE!", "{formula}");
        }
        assert_ne!(show(&format!("={name}(C2:C4,B2:B4,\">0\")")), "#VALUE!");
    }
    // COUNTIFS already checks every criterion range, including its orientation.
    check(&[
        ("=COUNTIFS(B2:B4,\">0\",C2:C3,\">0\")", "#VALUE!"),
        ("=COUNTIFS(B2:B3,\">0\",C2:D2,\">0\")", "#VALUE!"),
        ("=COUNTIFS(B2:B4,\">0\",C2:C4,\">0\")", "3"),
        ("=SUMIFS(SEQUENCE(2),B2:B4,\">0\")", "#VALUE!"),
        ("=SUMIFS(SEQUENCE(3),B2:B4,\">0\")", "6"),
    ]);
}

#[test]
fn fx2_invalid_targets_do_not_create_circular_dependencies() {
    for name in ["SUMIFS", "AVERAGEIFS", "MINIFS", "MAXIFS"] {
        let s = sheet(&[
            ("A1", "1"),
            ("A2", "1"),
            ("A3", "1"),
            ("B1", "2"),
            ("B2", "3"),
            ("B3", &format!("={name}(B1,A1:A3,\">0\")")),
        ]);
        assert_eq!(shown(&s, "B3"), "#VALUE!", "{name}");
    }
}

#[test]
fn fx2_blank_text_criteria_agree_with_blank_count() {
    let s = sheet(&[
        ("A2", "=\"\""),
        ("A3", "0"),
        ("A4", "Done"),
        ("A5", "=FALSE"),
        ("A6", "=\" \""),
        ("B1", "=COUNTIF(A1:A6,\"<>\")"),
        ("B2", "=COUNTIFS(A1:A6,\"<>\")"),
        ("B3", "=COUNTBLANK(A1:A6)"),
        ("B4", "=COUNTIF(A1:A6,\"\")"),
        ("B5", "=COUNTIFS(A1:A6,\"\")"),
    ]);
    let c = calc(&s);
    for (cell, expected) in [
        ("B1", 4.0),
        ("B2", 4.0),
        ("B3", 2.0),
        ("B4", 2.0),
        ("B5", 2.0),
    ] {
        assert_eq!(c.value(pos(cell)), Value::Num(expected), "{cell}");
    }
}

#[test]
fn fx2_sumproduct_propagates_errors_opposite_blanks() {
    for error in ["=1/0", "=NA()", "=#REF!"] {
        let mut s = sheet(&[
            ("A2", "2"),
            ("B2", "3"),
            ("B3", error),
            ("C1", "=SUMPRODUCT(A1:A3,B1:B3)"),
            ("C2", "=SUMPRODUCT(B1:B3,A1:A3)"),
            ("C3", "=IFERROR(SUMPRODUCT(A1:A3,B1:B3),9)"),
            ("C4", "=SUMPRODUCT(FILTER(D2:D3,SEQUENCE(2)>0),B2:B3)"),
        ]);
        let mut c = calc(&s);
        for cell in ["C1", "C2", "C4"] {
            assert_eq!(c.value(pos(cell)), c.value(pos("B3")), "{error}: {cell}");
        }
        assert_eq!(c.value(pos("C3")), Value::Num(9.0));
        s.enter(pos("B3"), "5");
        c.changed(&s, &[pos("B3")], c.moment());
        assert_eq!(c.value(pos("C1")), Value::Num(6.0));
        assert_eq!(c.value(pos("C2")), Value::Num(6.0));
        assert_eq!(c.value(pos("C4")), Value::Num(0.0));
        assert_eq!(c.values(), calc(&s).values());
    }
}

#[test]
fn edits_beside_reads_that_are_not_written_match_a_full_calculation() {
    let moment = (1, 46_000.0);
    for (cells, edit, at, value) in [
        // The target goes on past the range that IF chooses.
        (
            &[
                ("A1", "=LET(r,IF(TRUE,C1:C2),SUMIF(B1:B3,1,r))"),
                ("B3", "0"),
                ("C3", "=7"),
            ][..],
            ("B3", "1"),
            "A1",
            Value::Num(7.0),
        ),
        // Which formula is shown depends on a value.
        (
            &[
                ("A1", "=FORMULATEXT(LET(flag,B1,IF(flag,C1:C2,D1:D2)))"),
                ("B1", "=IF(TRUE,1,0)"),
                ("C1", "=10"),
                ("D1", "=20"),
            ],
            ("C1", "=11"),
            "A1",
            Value::text("=11"),
        ),
        // A whole column ends with the occupied area.
        (
            &[("A1", "1"), ("B1", "=INDEX(A:A,0)")],
            ("C2", "1"),
            "B2",
            Value::Empty,
        ),
        // D2 only needs D6, but it names itself. Without that, C3 and D5 would keep each other from
        // filling cells, or not, depending on which of them came first.
        (
            &[
                ("C3", "3"),
                ("D2", "=INDEX(D1:D9,6)&INDEX(C1:C9,5)"),
                ("D5", "=IF(C4=\"\",SEQUENCE(2),0)"),
            ],
            ("C3", "=IF(INDIRECT(\"D\"&2)=\"\",SEQUENCE(2),3)"),
            "D2",
            Value::Err(value::ErrorKind::Circular),
        ),
        // One that is no longer there, or gives one value, leaves nothing behind.
        (
            &[("A1", "=SEQUENCE(1)")],
            ("A1", "=ROW(A1)"),
            "A1",
            Value::Err(value::ErrorKind::Circular),
        ),
        (
            &[
                ("A1", "=LET(n,COUNTIF(B1:B2,\"\"),IF(n=C1,SEQUENCE(2),n))"),
                ("C1", "2"),
            ],
            ("C1", "0"),
            "A1",
            Value::Num(2.0),
        ),
        // A new circle goes through cells that a result fills just as before.
        (
            &[("A1", "=C1:C2"), ("C1", "5"), ("C2", "0"), ("B9", "=A2")],
            ("C2", "=B9"),
            "A1",
            Value::Err(value::ErrorKind::Circular),
        ),
        // Results that wait for blank cells take turns as when the canvas opens.
        (
            &[("B1", "=IF(A2=\"\",SEQUENCE(2),0)")],
            ("A1", "=IF(B2=\"\",SEQUENCE(2),0)"),
            "A1",
            Value::Num(1.0),
        ),
        (
            &[("B1", "=SEQUENCE(2,2)")],
            ("A2", "=IF(C2=\"\",SEQUENCE(1,2),1)"),
            "B1",
            Value::Err(value::ErrorKind::Spill),
        ),
        (
            &[("B1", "=SEQUENCE(2,2)"), ("D5", "=C2"), ("A3", "2")],
            ("A2", "=IF(INDIRECT(\"D\"&5)=\"\",SEQUENCE(1,A3),1)"),
            "B1",
            Value::Num(1.0),
        ),
        // A result can make a whole column longer.
        (
            &[("A1", "1"), ("A2", "1"), ("C1", "=COUNTIF(A:A,\"\")")],
            ("D1", "=SEQUENCE(50)"),
            "C1",
            Value::Num(48.0),
        ),
        // Two results that want the same cell always share it out in the same way.
        (
            &[("A2", "1"), ("B1", "=SEQUENCE(3)")],
            ("A2", "=SEQUENCE(1,3)"),
            "B1",
            Value::Err(value::ErrorKind::Spill),
        ),
        // A target can reach the formula's own cell without being read there.
        (
            &[
                ("A1", "1"),
                ("A2", "2"),
                ("C1", "2"),
                ("C2", "=LET(n,LOOKUP(B1,A1:A2,C1),SEQUENCE(n))"),
                ("B1", "0"),
            ],
            ("B1", "1"),
            "C3",
            Value::Num(2.0),
        ),
        // Formats can lead back to themselves where values don't.
        (
            &[
                ("A1", "=C1:D1"),
                ("D1", "=VLOOKUP(2,F1:G2,2,FALSE)"),
                ("F1", "1"),
                ("F2", "2"),
                ("G1", "=MAX(B1,0)"),
                ("G2", "50%"),
            ],
            ("G2", ""),
            "B1",
            Value::Num(0.0),
        ),
        // Formats come from cells that don't count, too.
        (
            &[
                ("A1", "=SUMIFS(C1:C2,B1:B2,1)"),
                ("B1", "0"),
                ("B2", "1"),
                ("C1", "=INDEX(D1,1)"),
                ("C2", "1"),
                ("D1", "50%"),
            ],
            ("C2", "2"),
            "A1",
            Value::Num(2.0),
        ),
    ] {
        let mut s = sheet(cells);
        let mut c = Calc::default();
        c.again(&s, moment);
        s.enter(pos(edit.0), edit.1);
        c.changed(&s, &[pos(edit.0)], moment);
        let mut full = Calc::default();
        full.again(&s, moment);
        assert_eq!(c.value(pos(at)), value, "{cells:?}");
        assert_eq!(c.values(), full.values(), "{cells:?}");
        assert_eq!(c.owner(pos("B2")), full.owner(pos("B2")), "{cells:?}");
    }
}

#[test]
fn formats_come_from_computed_lists_and_past_filled_blanks() {
    let mut s = sheet(&[
        ("A1", "Tea"),
        ("A2", "Milk"),
        ("B1", "$4.50"),
        ("B2", "$3"),
        ("B10", "$5"),
        ("D1", "=VLOOKUP(\"Tea\",SORT(A1:B2),2,FALSE)"),
        ("F1", "=B3:B12"),
        ("G1", "=SUM(F1:F10)"),
        ("H1", "=LET(price,B1,price*2)"),
    ]);
    let mut c = calc(&s);
    for _ in 0..2 {
        for (at, shown) in [("D1", "$4.50"), ("G1", "$5.00"), ("H1", "$9.00")] {
            assert_eq!(c.display(&s, pos(at)), shown, "{at}");
        }
        s.enter(pos("K1"), "=IF(TRUE,1,2)");
        c.changed(&s, &[pos("K1")], (1, 46_000.0));
    }
}

#[test]
fn blank_cells_are_counted_without_visiting_all_of_them() {
    let s = sheet(&[
        ("A5", "x"),
        ("B7", "=A1&\"\""),
        ("C1", "=COUNTIF(A4:ZY90000,\"\")"),
        ("C2", "=COUNTIFS(A4:A90000,\"\",B4:B90000,\"<>y\")"),
        ("C3", "=SUMIF(A4:A90000,\"\",B4)"),
        ("D9", "3"),
        ("D2", "=SUMIFS(D4:D90000,A4:A90000,\"\")"),
    ]);
    let c = calc(&s);
    let area = f64::from(701 * 89_997);
    assert_eq!(c.value(pos("C1")), Value::Num(area - 2.0));
    assert_eq!(c.value(pos("C2")), Value::Num(89_996.0));
    assert_eq!(c.value(pos("C3")), Value::Num(0.0));
    assert_eq!(c.value(pos("D2")), Value::Num(3.0));
}

#[test]
fn looking_for_a_format_uses_up_no_random_numbers() {
    let hidden = "=SUM(LET(r,IF(FALSE,INDIRECT(\"C\"&IF(B1,RANDBETWEEN(1,2),1)),C1:C2),r),RAND())";
    let mut s = sheet(&[("A1", hidden), ("B1", "=1"), ("C1", "1"), ("C2", "2")]);
    let mut c = calc(&s);
    s.enter(pos("C2"), "3");
    let moment = (1, 46_000.0);
    c.changed(&s, &[pos("C2")], moment);
    let mut full = Calc::default();
    full.again(&s, moment);
    assert_eq!(c.value(pos("A1")), full.value(pos("A1")));
}

#[test]
fn fx20_generated_criteria_wait_for_their_unwritten_targets() {
    let mut s = sheet(&[
        ("A1", "=SUMIF(SEQUENCE(2),\">0\",B1)"),
        ("B1", "2"),
        ("B2", "=C1"),
        ("C1", "=3"),
        ("D1", "=IFERROR(A1,9)"),
    ]);
    let mut c = calc(&s);
    assert_eq!(c.value(pos("A1")), Value::Num(5.0));
    assert_eq!(c.value(pos("D1")), Value::Num(5.0));
    for input in ["4", "=3", "=A1"] {
        s.enter(pos("C1"), input);
        c.changed(&s, &[pos("C1")], c.moment());
        let mut full = Calc::default();
        full.again(&s, c.moment());
        assert_eq!(c.values(), full.values(), "{input}");
    }
    for (formula, expected) in [
        ("=AVERAGEIF(SEQUENCE(2),\">0\",B1)", 2.5),
        ("=LOOKUP(2,SEQUENCE(2),B1)", 3.0),
    ] {
        let s = sheet(&[("A1", formula), ("B1", "2"), ("B2", "=C1"), ("C1", "=3")]);
        assert_eq!(calc(&s).value(pos("A1")), Value::Num(expected), "{formula}");
    }
    let mut s = sheet(&[
        (
            "A1",
            "=LET(amt,B1:B3,SUMIFS(amt,C1:C3,\"\",amt,\">0\")/SUMIF(amt,\">0\"))",
        ),
        ("B1", "10"),
        ("B2", "20"),
        ("B3", "30"),
    ]);
    let mut c = calc(&s);
    assert_eq!(c.value(pos("A1")), Value::Num(1.0));
    s.enter(pos("D1"), "unrelated");
    c.changed(&s, &[pos("D1")], c.moment());
    assert_eq!(c.value(pos("A1")), Value::Num(1.0));
}

#[test]
fn fx20_generated_totals_keep_the_format_of_contributing_cells() {
    for (criterion, value, shown) in [(">1", 10.0, "$10.00"), (">3", 0.0, "0")] {
        let mut s = sheet(&[
            ("A1", &format!("=SUMIF(SEQUENCE(2),\"{criterion}\",B1)")),
            ("B1", "=5%"),
            ("B2", "$10"),
            ("C1", "=IFERROR(A1,9)"),
        ]);
        let mut c = calc(&s);
        assert_eq!(c.value(pos("A1")), Value::Num(value));
        assert_eq!(c.display(&s, pos("A1")), shown);
        s.enter(pos("D1"), "unrelated");
        c.changed(&s, &[pos("D1")], c.moment());
        let mut full = Calc::default();
        full.again(&s, c.moment());
        assert_eq!(c.values(), full.values());
        assert_eq!(c.display(&s, pos("C1")), shown);
    }
}

#[test]
fn fx20_circular_components_wait_for_external_pending_reads() {
    let s = sheet(&[
        ("A1", "1"),
        ("A2", "=B2+C2"),
        ("B2", "=IFERROR(SUMIF(SEQUENCE(1),\">0\",A2),7)"),
        ("C2", "=IFERROR(SUMIF(SEQUENCE(D1),\">0\",A1),8)"),
        ("D1", "=2"),
        ("E1", "=IFERROR(C2,9)"),
    ]);
    let c = calc(&s);
    for at in ["A2", "B2", "C2"] {
        assert_eq!(
            c.value(pos(at)),
            Value::Err(value::ErrorKind::Circular),
            "{at}"
        );
    }
    assert_eq!(c.value(pos("E1")), Value::Num(9.0));
}

#[test]
fn fx20_circular_formulas_discover_reads_after_the_first_missing_value() {
    let s = sheet(&[
        (
            "A1",
            "=SUMIF(SEQUENCE(1),\">0\",B1)+SUMIF(SEQUENCE(2),\">0\",C1)",
        ),
        ("B1", "=IFERROR(A1,7)"),
        ("C1", "2"),
        ("C2", "=IFERROR(A1,8)"),
        ("D1", "=IFERROR(C2,9)"),
    ]);
    let c = calc(&s);
    for at in ["A1", "B1", "C2"] {
        assert_eq!(
            c.value(pos(at)),
            Value::Err(value::ErrorKind::Circular),
            "{at}"
        );
    }
    assert_eq!(c.value(pos("C1")), Value::Num(2.0));
    assert_eq!(c.value(pos("D1")), Value::Num(9.0));
}

#[test]
fn fx20_known_generated_targets_are_scheduled_as_one_batch() {
    let mut s = sheet(&[("A1", "=SUMIF(SEQUENCE(10000),\">0\",B1)")]);
    for row in 0..10_000 {
        s.enter(Pos::new(1, row), "=1");
    }
    let c = calc(&s);
    assert_eq!(c.value(pos("A1")), Value::Num(10_000.0));
    assert!(c.evaluated <= 10_002, "{} evaluations", c.evaluated);
}

#[test]
fn dynamic_references_read_single_cells_and_validate_inputs() {
    check(&[
        ("=INDIRECT(\"B2\")", "3"),
        ("=INDIRECT(\"R2C2\",FALSE)", "3"),
        ("=INDIRECT(\"R[1]C[-24]\",FALSE)", "3"),
        ("=SUM(INDIRECT(\"B2\"),INDIRECT(\"B3\"))", "13"),
        ("=INDIRECT(\"not a cell\")", "#REF!"),
        ("=INDIRECT(\"\")", "#REF!"),
        ("=INDIRECT(1/0)", "#DIV/0!"),
        ("=INDIRECT()", "#VALUE!"),
        ("=INDIRECT(\"B2:B3\")", "#REF!"),
        ("=INDIRECT(\"B2\",TRUE,1)", "#VALUE!"),
        ("=INDIRECT(\"B2\",1/0)", "#DIV/0!"),
    ]);
}

#[test]
fn dynamic_references_wait_for_selectors_and_keep_inactive_branches_inactive() {
    for formula in [
        "=LAMBDA(price,price*1.2)(INDIRECT(A2))",
        "=LAMBDA(address,INDIRECT(address)*1.2)(A2)",
    ] {
        let mut s = sheet(&[("A2", "B2"), ("B2", "10"), ("C2", formula)]);
        let mut c = calc(&s);
        assert_eq!(c.value(pos("C2")), Value::Num(12.0));
        s.enter(pos("B2"), "20");
        c.changed(&s, &[pos("B2")], c.moment());
        assert_eq!(c.value(pos("C2")), Value::Num(24.0), "{formula}");
    }
    for (formula, expected) in [
        ("=LET(target,INDIRECT(\"A2\"),target)", "7"),
        ("=IFERROR(A2,INDIRECT(C1))", "7"),
        ("=IFNA(A2,INDIRECT(C1))", "7"),
        ("=CHOOSE(2,INDIRECT(C1),A2)", "7"),
        ("=IFS(TRUE,A2,TRUE,INDIRECT(C1))", "7"),
        ("=SWITCH(1,1,A2,2,INDIRECT(C1))", "7"),
        ("=ROWS(INDIRECT(\"A1\"))", "1"),
        ("=ROW(INDIRECT(\"A2\"))", "2"),
        ("=INDIRECT(\"A1\")", "#CIRC!"),
    ] {
        let s = sheet(&[("A1", formula), ("A2", "7"), ("C1", "A1")]);
        assert_eq!(shown(&s, "A1"), expected, "{formula}");
    }
    let s = sheet(&[
        ("A1", "=INDIRECT(INDIRECT(INDIRECT(\"B1\")))"),
        ("B1", "=\"B2\""),
        ("B2", "=\"A2\""),
        ("A2", "=7"),
    ]);
    assert_eq!(calc(&s).value(pos("A1")), Value::Num(7.0));
}

#[test]
fn dynamic_references_joined_cycles_and_generated_ranges_are_stable() {
    let mut s = sheet(&[
        ("A1", "2"),
        ("A2", "=INDIRECT(\"C1\")"),
        ("B1", "=SUMIF(SEQUENCE(2),\">0\",A1)"),
        ("C1", "=3"),
    ]);
    let mut c = calc(&s);
    assert_eq!(c.value(pos("B1")), Value::Num(5.0));
    s.enter(pos("D1"), "unrelated");
    c.changed(&s, &[pos("D1")], c.moment());
    assert_eq!(c.values(), calc(&s).values());
    for cells in [
        vec![
            ("A1", "=B1+C1"),
            ("B1", "=IFERROR(INDIRECT(\"A1\"),7)"),
            ("C1", "=IFERROR(INDIRECT(D1),8)"),
            ("D1", "=\"A1\""),
        ],
        vec![
            ("A1", "=INDIRECT(\"B1\")+INDIRECT(\"C1\")"),
            ("B1", "=IFERROR(A1,7)"),
            ("C1", "=IFERROR(A1,8)"),
        ],
    ] {
        let mut s = sheet(&cells);
        let mut c = calc(&s);
        for at in ["A1", "B1", "C1"] {
            assert_eq!(
                c.value(pos(at)),
                Value::Err(value::ErrorKind::Circular),
                "{at}"
            );
        }
        s.enter(pos("E1"), "1");
        c.changed(&s, &[pos("E1")], c.moment());
        assert_eq!(c.values(), calc(&s).values());
    }
}

#[test]
fn dynamic_references_keep_selected_price_and_discount_units() {
    for formula in [
        "=INDIRECT(\"B2\")",
        "=CHOOSE(2,INDIRECT(\"B1\"),INDIRECT(\"B2\"))",
        "=IF(FALSE,INDIRECT(\"B1\"))+INDIRECT(\"B2\")",
    ] {
        let s = sheet(&[("A1", formula), ("B1", "$10"), ("B2", "50%")]);
        assert_eq!(shown(&s, "A1"), "50%", "{formula}");
    }
    let mut s = sheet(&[
        ("A1", "=XLOOKUP(INDIRECT(\"D1\"),B1:B2,C1:C2)"),
        ("B1", "Tax"),
        ("B2", "Price"),
        ("C1", "=5%"),
        ("C2", "$5"),
        ("D1", "Price"),
    ]);
    let mut c = calc(&s);
    assert_eq!(c.display(&s, pos("A1")), "$5.00");
    s.enter(pos("D2"), "Note");
    c.changed(&s, &[pos("D2")], c.moment());
    assert_eq!(c.display(&s, pos("A1")), "$5.00");
    let mut s = sheet(&[
        ("A2", "Lee"),
        ("B2", "Acme"),
        ("C2", "$8"),
        ("D2", "Flat"),
        ("E2", "F2"),
        ("F2", "$5"),
        ("G2", "=XLOOKUP(A2,B2,C2,IF(D2=\"Rate\",5%,INDIRECT(E2)))"),
    ]);
    let mut c = calc(&s);
    assert_eq!(c.display(&s, pos("G2")), "$5.00");
    s.enter(pos("D2"), "Rate");
    c.changed(&s, &[pos("D2")], c.moment());
    assert_eq!(c.display(&s, pos("G2")), "5%");
    check(&[("=CHOOSE(2,INDIRECT(\"C2\"),INDIRECT(\"B2\"))", "3")]);
}

#[test]
fn dynamic_references_batch_large_determined_ranges() {
    let mut s = sheet(&[
        ("A1", "=SUMPRODUCT(B2:K1001,L2:U1001)+INDIRECT(\"V1\")"),
        ("V1", "0"),
    ]);
    for row in 1..=1000 {
        for col in 1..=20 {
            s.enter(Pos::new(col, row), "=1");
        }
    }
    let c = calc(&s);
    assert_eq!(c.value(pos("A1")), Value::Num(10_000.0));
    assert!(c.evaluated <= 20_002, "{} evaluations", c.evaluated);
}

#[test]
fn fx7_historical_dates_keep_their_time_and_editable_text() {
    for (input, day, shown) in [
        (
            "1899-12-29 12:00",
            date::serial(1899, 12, 29),
            "Dec 29, 1899 12:00 PM",
        ),
        (
            "1899-12-30 12:00",
            date::serial(1899, 12, 30),
            "Dec 30, 1899 12:00 PM",
        ),
        (
            "1800-01-01 12:00",
            date::serial(1800, 1, 1),
            "Jan 1, 1800 12:00 PM",
        ),
    ] {
        let s = sheet(&[("A1", input)]);
        let c = calc(&s);
        assert_eq!(c.value(pos("A1")), Value::Num(day + 0.5), "{input}");
        assert_eq!(c.display(&s, pos("A1")), shown, "{input}");
        assert_eq!(
            value::editable(&(day + 0.5).to_string(), Format::Date),
            shown
        );
    }
    let s = sheet(&[("A1", "=TIMEVALUE(\"9:30\")")]);
    assert_eq!(calc(&s).value(pos("A1")), Value::Num(9.5 / 24.0));
    assert_eq!(value::parse_literal("1:2").0, Value::text("1:2"));
}

#[test]
fn fx7_saved_automatic_historical_timestamps_keep_date_display() {
    for format in [Format::Auto, Format::Text] {
        let mut s = Sheet::default();
        s.put(
            pos("A1"),
            Cell {
                input: "1899-12-29 12:00".into(),
                style: Style {
                    format,
                    ..Style::default()
                },
                ..Cell::default()
            },
        );
        let c = calc(&s);
        if format == Format::Auto {
            assert_eq!(c.value(pos("A1")), Value::Num(-0.5));
            assert_eq!(c.display(&s, pos("A1")), "Dec 29, 1899 12:00 PM");
        } else {
            assert_eq!(c.value(pos("A1")), Value::text("1899-12-29 12:00"));
        }
    }
}

#[test]
fn address_text_functions_cover_modes_limits_and_wrong_arguments() {
    check(&[
        ("=ADDRESS(2,3)", "$C$2"),
        ("=ADDRESS(2,3,2)", "C$2"),
        ("=ADDRESS(2,3,3)", "$C2"),
        ("=ADDRESS(2,3,4)", "C2"),
        ("=ADDRESS(2,3,1,FALSE)", "R2C3"),
        ("=ADDRESS(2,3,2,FALSE)", "R2C[3]"),
        ("=ADDRESS(2,3,3,FALSE)", "R[2]C3"),
        ("=ADDRESS(2,3,4,FALSE)", "R[2]C[3]"),
        ("=ADDRESS(-1,0,4,FALSE)", "R[-1]C"),
        ("=ADDRESS(0,-1,4,FALSE)", "RC[-1]"),
        ("=ADDRESS(0,0,4,FALSE)", "RC"),
        ("=ADDRESS(1,-1,2,FALSE)", "R1C[-1]"),
        ("=ADDRESS(-1,1,3,FALSE)", "R[-1]C1"),
        ("=ADDRESS(-1,1,2,FALSE)", "#VALUE!"),
        ("=ADDRESS(-1,1,4,TRUE)", "#VALUE!"),
        (
            "=ADDRESS(2.9,3.9,,TRUE,\"Bob's sales\")",
            "'Bob''s sales'::$C$2",
        ),
        ("=ADDRESS(1048576,16384)", "$XFD$1048576"),
        ("=ADDRESS(0,1)", "#VALUE!"),
        ("=ADDRESS(1,1,5)", "#VALUE!"),
        ("=ADDRESS(\"no\",1)", "#VALUE!"),
        ("=ADDRESS(1/0,1)", "#DIV/0!"),
        ("=ADDRESS(1)", "#VALUE!"),
        ("=ADDRESS(A5,1)", "#VALUE!"),
        ("=ADDRESS(1e300,1)", "#VALUE!"),
        ("=ADDRESS(1,1,1,TRUE,\"\",2)", "#VALUE!"),
    ]);
}

#[test]
fn address_text_functions_read_original_formulas_without_value_dependencies() {
    let mut s = sheet(&[
        ("A1", "=FORMULATEXT(A1)"),
        ("B1", "=1/0"),
        ("C1", "=FORMULATEXT(B1:B2)"),
        ("D1", "=FORMULATEXT(A2)"),
        ("E1", "=FORMULATEXT(B2)"),
        ("F1", "=FORMULATEXT(1/0)"),
        ("G1", "=FORMULATEXT(B1,B2)"),
        ("H1", "=FORMULATEXT(\"B1\")"),
    ]);
    s.enter(pos("A2"), "=7");
    s.restyle(Rect::cell(pos("A2")), |style| style.format = Format::Text);
    let c = calc(&s);
    for (p, value) in [
        ("A1", "=FORMULATEXT(A1)"),
        ("C1", "=1/0"),
        ("D1", "#N/A"),
        ("E1", "#N/A"),
        ("F1", "#DIV/0!"),
        ("G1", "#VALUE!"),
        ("H1", "#VALUE!"),
    ] {
        assert_eq!(c.display(&s, pos(p)), value, "{p}");
    }
    s.enter(pos("B1"), "=2+3");
    assert_eq!(calc(&s).display(&s, pos("C1")), "=2+3");
    let s = sheet(&[
        ("A1", "=FORMULATEXT(1/B1)"),
        ("B1", "=2"),
        ("C1", "=FORMULATEXT(1/B1)"),
        ("D1", "=FORMULATEXT(LET(r,D1,r))"),
    ]);
    let c = calc(&s);
    for p in ["A1", "C1"] {
        assert_eq!(c.display(&s, pos(p)), "#VALUE!");
    }
    assert_eq!(c.display(&s, pos("D1")), "=FORMULATEXT(LET(r,D1,r))");
}

#[test]
fn spark_keeps_the_numbers_and_reads_as_blocks_in_text() {
    // Text and blanks in the range are left out, and errors come through.
    check(&[
        ("=SPARK(B1:B5)", "▁█▅"),
        ("=SPARK(A1:A5)", ""),
        ("=SPARK(2,2)", "▅▅"),
        ("=SPARK(B2:C2,1/0)", "#DIV/0!"),
        ("=SPARK(B2:B4)+1", "#VALUE!"),
        ("=IF(B2>1,SPARK(C2:C4),0)", "▆█▁"),
    ]);
    // A long run is thinned without losing its one spike or where it ends.
    let mut s = sheet(&[("B1", "=SPARK(A:A)")]);
    for r in 0..5000 {
        let n = match r {
            2503 => "90",
            4999 => "45",
            _ => "0",
        };
        s.enter(Pos::new(0, r), n);
    }
    let Value::Spark(ns) = calc(&s).value(pos("B1")) else {
        panic!("not a line");
    };
    assert!(ns.len() < 250 && ns.contains(&90.0), "{}", ns.len());
    assert_eq!(ns.last(), Some(&45.0));
}

#[test]
fn operators_follow_spreadsheet_precedence() {
    check(&[
        ("=1+2*3", "7"),
        ("=(1+2)*3", "9"),
        ("=-2^2", "4"),
        ("=2^3^2", "64"),
        ("=2^-1", "0.5"),
        ("=10-4-3", "3"),
        ("=50%*8", "4"),
        ("=1+2&3+4", "37"),
        ("=1&2=\"12\"", "TRUE"),
        ("=0.1+0.2=0.3", "TRUE"),
        ("=0.1+0.2", "0.3"),
        ("=\"a\"=\"A\"", "TRUE"),
        ("=\"say \"\"hi\"\"\"", "say \"hi\""),
        ("=1/3", "0.3333333333"),
        ("=B2<>B3", "TRUE"),
        ("=\"5\"+1", "6"),
    ]);
}

#[test]
fn errors_name_what_went_wrong() {
    check(&[
        ("=1/0", "#DIV/0!"),
        ("=A2+1", "#VALUE!"),
        ("=NOPE(1)", "#NAME?"),
        ("=nope", "#NAME?"),
        ("=SQRT(-1)", "#NUM!"),
        ("=1+", "#ERROR!"),
        ("=SUM(1,2", "#ERROR!"),
        ("=SUM(1/0,2)", "#DIV/0!"),
        ("=IFERROR(1/0,\"none\")", "none"),
        ("=VLOOKUP(\"Kiwi\",A2:C5,2,FALSE)", "#N/A"),
        ("=VLOOKUP(\"Pear\",A2:C5,4,FALSE)", "#REF!"),
        ("=AVERAGE(D1:D9)", "#DIV/0!"),
    ]);
}

/// Division with whole numbers says what comes out for decimals.
#[test]
fn rounding_to_multiples_is_exact_for_decimals() {
    let mut seed = 7u64;
    let mut next = |below: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % below
    };
    for _ in 0..20_000 {
        let size = 10u64.pow(next(9) as u32 + 1);
        let (a, b) = (next(size) as i64, next(1_000) as i64 + 1);
        let scale = 10i64.pow(next(7) as u32);
        let (n, step) = (a as f64 / scale as f64, b as f64 / scale as f64);
        let part = |whole: i64| whole as f64 / scale as f64;
        let formulas = ["FLOOR", "CEILING", "MOD", "QUOTIENT"].map(|f| format!("={f}({n},{step})"));
        let [f, c, m, q] = formulas.each_ref().map(String::as_str);
        let done = calc(&sheet(&[("A1", f), ("B1", c), ("C1", m), ("D1", q)]));
        let up = if a % b == 0 { a } else { a - a % b + b };
        for (cell, expected) in [
            ("A1", part(a - a % b)),
            ("B1", part(up)),
            ("C1", part(a % b)),
            ("D1", (a / b) as f64),
        ] {
            assert_eq!(
                done.value(pos(cell)),
                Value::Num(expected),
                "{cell} {n} {step}"
            );
        }
    }
}

#[test]
fn array_functions_work_inside_formulas_and_lazy_branches() {
    check(&[
        ("=SUM(FILTER(B2:B4,B2:B4>5))", "17"),
        ("=ROWS(UNIQUE(A2:A5))", "4"),
        (
            "=TEXTJOIN(\", \",TRUE,SORT(A2:A5))",
            "Apple, Apricot, Pear, Plum",
        ),
        ("=SUM(TRANSPOSE(B2:C4))", "23.75"),
        ("=SUM(B2:B4*C2:C4)", "26.25"),
        ("=SUM(IFERROR(FILTER(B2:B4,B2:B4>5),1/0))", "17"),
        ("=IFNA(FILTER(B2:B4,B2:B4>99),\"none\")", "none"),
        ("=SUM(IFS(FALSE,1/0,TRUE,SEQUENCE(2)))", "3"),
        ("=SUM(SWITCH(2,1,1/0,2,SEQUENCE(2)))", "3"),
        ("=SUM(CHOOSE(2,1/0,SEQUENCE(2)))", "3"),
        ("=SUM(LET(r,FILTER(B2:B4,B2:B4>5),IFERROR(r,1/0)))", "17"),
        ("=SUM(IF(TRUE,B2:B4,1/0))", "20"),
        ("=IFERROR(INDEX(FILTER(B2:B4,B2:B4>9),1),0)", "10"),
        ("=COUNTIF(FILTER(B2:B4,B2:B4>9),\">0\")", "1"),
        ("=LET(r,FILTER(B2:B4,B2:B4>9),COUNTIF(r,\">0\"))", "1"),
        ("=SUM(FILTER(A2:A5,B2:B5>9))", "0"),
        ("=COUNTIF(FILTER(A2:A5,B2:B5>99,\"\"),\"Apple\")", "0"),
        ("=COUNTIF(IFNA(SEQUENCE(1)*NA(),\"\"),\"Apple\")", "0"),
        ("=IFNA(ROWS(FILTER(A2:A5,B2:B5>99,NA())),0)", "0"),
        ("=COUNTIF(1/0,\">0\")", "#DIV/0!"),
        ("=IFNA(INDEX(FILTER(B2:B4,B2:B4>99),2),123)", "123"),
        ("=ISBLANK(CHOOSE(1,D1))", "TRUE"),
        ("=ISBLANK(IFNA(NA(),D1))", "TRUE"),
        (
            "=TEXTJOIN(\", \",FALSE,IFERROR(SEQUENCE(3)/(SEQUENCE(3)-2),\"none\"))",
            "-1, none, 3",
        ),
    ]);
}

#[test]
fn shape_arrays_wrap_expand_count_and_lookup_whole_axes() {
    check(&[
        (
            "=TEXTJOIN(\",\",FALSE,IFNA(WRAPROWS(SEQUENCE(5),2),0))",
            "1,2,3,4,5,0",
        ),
        (
            "=TEXTJOIN(\",\",FALSE,IFNA(WRAPCOLS(SEQUENCE(5),2),0))",
            "1,3,5,2,4,0",
        ),
        ("=COLUMNS(WRAPROWS(SEQUENCE(3),99))", "3"),
        ("=ROWS(WRAPCOLS(SEQUENCE(3),99))", "3"),
        ("=SUM(EXPAND(SEQUENCE(2),3,2,0))", "3"),
        ("=SUM(IFNA(EXPAND(SEQUENCE(2),3,2),0))", "3"),
        ("=EXPAND(SEQUENCE(2),1)", "#VALUE!"),
        ("=WRAPROWS(SEQUENCE(2),0)", "#VALUE!"),
        ("=WRAPCOLS(SEQUENCE(2,2),2)", "#VALUE!"),
        (
            "=TEXTJOIN(\",\",FALSE,FREQUENCY(SEQUENCE(5),SEQUENCE(2,1,2,2)))",
            "2,2,1",
        ),
        (
            "=TEXTJOIN(\",\",FALSE,FREQUENCY(SEQUENCE(5),SEQUENCE(2,1,4,-3)))",
            "3,1,1",
        ),
        (
            "=TEXTJOIN(\",\",FALSE,FREQUENCY(SEQUENCE(5),SEQUENCE(2,1,2,0)))",
            "2,0,3",
        ),
        ("=SUM(FREQUENCY(B2:B5,SEQUENCE(2)))", "3"),
        (
            "=TEXTJOIN(\",\",FALSE,XLOOKUP(\"Pear\",A2:A4,B2:C4))",
            "10,2",
        ),
        (
            "=TEXTJOIN(\",\",FALSE,XLOOKUP(2,SEQUENCE(1,3),SEQUENCE(2,3)))",
            "2,5",
        ),
        ("=SUM(XLOOKUP(\"Missing\",A2:A4,B2:C4,SEQUENCE(2)))", "3"),
        ("=SUM(XLOOKUP(\"Pear\",A2:A4,B2:C4,1/0))", "12"),
        ("=SUM(XLOOKUP(1,SEQUENCE(1),SEQUENCE(2)))", "3"),
        ("=SUM(XLOOKUP(1,SEQUENCE(1),SEQUENCE(1,2)))", "3"),
        ("=SUM(XLOOKUP(\"P*\",A2:A4,B2:C4,0,2,-1))", "12"),
        ("=SUM(XLOOKUP(2.5,SEQUENCE(3),SEQUENCE(3,2),0,1))", "11"),
        (
            "=SUM(XLOOKUP(1,SEQUENCE(3,1,1,0),SEQUENCE(3,2),0,0,-1))",
            "11",
        ),
        ("=XLOOKUP(1,SEQUENCE(2),SEQUENCE(3,2),\"none\")", "#VALUE!"),
        (
            "=TEXTJOIN(\",\",FALSE,XMATCH(SEQUENCE(3),SEQUENCE(3)))",
            "1,2,3",
        ),
        (
            "=TEXTJOIN(\",\",FALSE,XMATCH(SEQUENCE(1,3),SEQUENCE(3)))",
            "1,2,3",
        ),
        ("=SUM(XMATCH(SEQUENCE(2,1,2),SEQUENCE(3)))", "5"),
        ("=COUNTIF(XMATCH(A2:A2,A2:A4),\">0\")", "1"),
        (
            "=COUNTIF(XMATCH(UNIQUE(SEQUENCE(2,1,1,0)),SEQUENCE(3)),\">0\")",
            "1",
        ),
        ("=SUM(IFNA(XMATCH(SEQUENCE(3,1,2),SEQUENCE(3)),0))", "5"),
        ("=ROWS(UNIQUE(SEQUENCE(2,2,1,0),TRUE))", "2"),
    ]);
    let s = sheet(&[
        ("A1", "1"),
        ("A2", "2"),
        ("A3", "3"),
        ("B1", "50%"),
        ("C1", "=INDEX(EXPAND(A1,1,2,B1),1,2)"),
        ("C2", "=INDEX(WRAPROWS(A1:A3,2,B1),2,2)"),
    ]);
    assert_eq!(shown(&s, "C1"), "50%");
    assert_eq!(shown(&s, "C2"), "50%");
}

#[test]
fn lambda_callbacks_name_values_preserve_grids_and_stop_bad_calls() {
    check(&[
        ("=LAMBDA(x,x*2)(5)", "10"),
        (
            "=LET(offset,10,f,LAMBDA(x,x+offset),LET(offset,20,f(2)))",
            "12",
        ),
        ("=SUM(MAP(SEQUENCE(3),SEQUENCE(3),LAMBDA(x,y,x*y)))", "14"),
        ("=REDUCE(0,SEQUENCE(3),LAMBDA(a,v,a+v))", "6"),
        ("=SUM(REDUCE(0,SEQUENCE(2),LAMBDA(a,v,VSTACK(a,v))))", "3"),
        (
            "=TEXTJOIN(\",\",FALSE,SCAN(0,SEQUENCE(3),LAMBDA(a,v,a+v)))",
            "1,3,6",
        ),
        (
            "=TEXTJOIN(\",\",FALSE,BYROW(SEQUENCE(2,2),LAMBDA(r,SUM(r))))",
            "3,7",
        ),
        (
            "=TEXTJOIN(\",\",FALSE,BYCOL(SEQUENCE(2,2),LAMBDA(c,SUM(c))))",
            "4,6",
        ),
        ("=SUM(MAKEARRAY(2,3,LAMBDA(r,c,r*c)))", "18"),
        ("=SUM(IFERROR(MAP(SEQUENCE(2),LAMBDA(x,1/0)),7))", "14"),
        ("=MAP(SEQUENCE(3),LAMBDA(x,y,x+y))", "#VALUE!"),
        ("=MAP(SEQUENCE(3),LAMBDA(x,SEQUENCE(2)))", "#VALUE!"),
        ("=LAMBDA(x,x,x)(1)", "#VALUE!"),
        ("=LAMBDA(f,f(f))(LAMBDA(f,f(f)))", "#NUM!"),
        ("=ROWS(MAKEARRAY(100001,1,LAMBDA(r,c,r)))", "#NUM!"),
        (
            "=REDUCE(\"\",SEQUENCE(40),LAMBDA(a,v,a&\",\"&a))",
            "#VALUE!",
        ),
        ("=LET(f,LAMBDA(r,SUMIF(r,\">0\",B3)),f(A3:A4))", "#VALUE!"),
        ("=LAMBDA(v,SUMIF(A3:A4,\">0\",v))(B3)", "#VALUE!"),
    ]);
    let s = sheet(&[
        ("A3", "1"),
        ("A4", "2"),
        ("B3", "10"),
        ("B4", "=A4*10"),
        ("B2", "=LAMBDA(rule,SUMIF(A3:A4,rule,B3))(\">0\")"),
    ]);
    assert_eq!(shown(&s, "B2"), "30");
}

#[test]
fn textbetween_counts_closers_only_after_the_selected_opening() {
    check(&[
        (r#"=TEXTBETWEEN("a,B,c",",",",")"#, "B"),
        (r#"=TEXTBETWEEN("[one][Two][3]","[","]",-2,-1)"#, "Two][3"),
        (r#"=TEXTBETWEEN("]a[b]c]","[","]",,2)"#, "b]c"),
        (r#"=TEXTBETWEEN("StraßeÄEND","STRASSE","end")"#, "Ä"),
        (r#"=TEXTBETWEEN("[]","[","]")"#, ""),
        (r#"=TEXTBETWEEN("]a[b","[","]")"#, "#N/A"),
        (r#"=TEXTBETWEEN("[a]","[","]",1,-2)"#, "#N/A"),
        (r#"=TEXTBETWEEN("[a]","[","]",0)"#, "#VALUE!"),
        (r#"=TEXTBETWEEN("[a]","","]")"#, "#VALUE!"),
        (r#"=TEXTBETWEEN("[a]","[")"#, "#VALUE!"),
    ]);
}

#[test]
fn text_arrays_split_select_unicode_and_keep_missing_fields() {
    check(&[
        (
            "=TEXTJOIN(\"|\",FALSE,TEXTSPLIT(\"a--b--c\",\"--\"))",
            "a|b|c",
        ),
        (
            "=TEXTJOIN(\"|\",FALSE,IFNA(TEXTSPLIT(\"a,b;c\",\",\",\";\"),\"\"))",
            "a|b|c|",
        ),
        ("=ROWS(TEXTSPLIT(\"a;b\",,\";\"))", "2"),
        (
            "=TEXTJOIN(\"|\",FALSE,TEXTSPLIT(\"aÉbéc\",\"é\",,,1))",
            "a|b|c",
        ),
        (
            "=TEXTJOIN(\"|\",FALSE,SPLIT(\"a--b\",\"-\",TRUE,FALSE))",
            "a||b",
        ),
        (
            "=TEXTJOIN(\"|\",FALSE,SPLIT(\"a--b\",\"--\",FALSE,FALSE))",
            "a|b",
        ),
        ("=SUM(SPLIT(\"1,2\",\",\"))", "3"),
        ("=SUM(TEXTSPLIT(\"1,2\",\",\"))", "0"),
        ("=TEXTBEFORE(\"a/b/c\",\"/\",-1)", "a/b"),
        ("=TEXTAFTER(\"a/b/c\",\"/\",-1)", "c"),
        ("=TEXTBEFORE(\"a/b/c\",\"/\",2)", "a/b"),
        ("=TEXTAFTER(\"a/b\",\"/\",2,,TRUE)", ""),
        ("=TEXTBEFORE(\"a/b\",\"/\",2,,TRUE)", "a/b"),
        ("=TEXTAFTER(\"a/b\",\"/\",-2,,TRUE)", "a/b"),
        ("=TEXTBEFORE(\"aÉb\",\"é\",1,1)", "a"),
        ("=TEXTAFTER(\"abc\",\"\",1)", "abc"),
        ("=TEXTBEFORE(\"abc\",\"\",-1)", "abc"),
        ("=TEXTAFTER(\"abc\",\"/\",1,0,FALSE,\"none\")", "none"),
        ("=SUM(TEXTAFTER(\"abc\",\"/\",1,0,FALSE,SEQUENCE(2)))", "3"),
        ("=TEXTAFTER(\"abc\",\"/\",0)", "#VALUE!"),
        ("=TEXTBEFORE(\"abc\",\"/\")", "#N/A"),
        ("=TEXTSPLIT(\"a\",\"\")", "#VALUE!"),
        ("=SPLIT(\"\",\",\")", "#VALUE!"),
        ("=INDEX(SPLIT(\"Ana,,Li\",\",\",FALSE,FALSE),1,2)", ""),
        (
            "=INDEX(SPLIT(\"NL,'s-Hertogenbosch\",\",\"),1,2)",
            "'s-Hertogenbosch",
        ),
        ("=TEXTAFTER(\"ΚΩΔΙΚΟΣ 123\",\"ΚΩΔΙΚΟΣ \",1,1)", "123"),
        ("=TEXTAFTER(\"Κωδικός 123\",\"ΚΩΔΙΚΌΣ \",1,1)", "123"),
        ("=TEXTBEFORE(\"\",\"@\")", ""),
        ("=TEXTAFTER(\"AB\",\"-\",3,0,FALSE,\"missing\")", "#VALUE!"),
        ("=TEXTAFTER(\"INV---104\",\"--\",-1)", "104"),
        ("=TEXTAFTER(\"GRÖẞE: XL\",\"Größe: \",1,1,0,\"\")", "XL"),
        ("=TEXTAFTER(\"Maßstab\",\"ß\",-1,1)", "stab"),
    ]);
}

#[test]
fn array_ranges_select_stack_sort_and_return_index_rows() {
    check(&[
        ("=SUM(TAKE(SEQUENCE(3,4),-2,-1))", "20"),
        ("=SUM(DROP(SEQUENCE(3,3),1,-1))", "24"),
        ("=ROWS(TAKE(SEQUENCE(3),99))", "3"),
        (
            "=TEXTJOIN(\",\",FALSE,CHOOSECOLS(SEQUENCE(3,3),3,1))",
            "3,1,6,4,9,7",
        ),
        ("=SUM(CHOOSEROWS(SEQUENCE(3,2),-1,1))", "14"),
        ("=TEXTJOIN(\",\",FALSE,SORTBY(SEQUENCE(3),B2:B4))", "1,3,2"),
        (
            "=TEXTJOIN(\",\",FALSE,SORTBY(SEQUENCE(3),B2:B4,-1))",
            "2,3,1",
        ),
        ("=INDEX(SORT(A2:C4,3,FALSE,2,FALSE),1,1)", "Pear"),
        (
            "=TEXTJOIN(\",\",FALSE,SORTBY(A2:A5,B2:B5,-1))",
            "Pear,Apricot,Apple,Plum",
        ),
        (
            "=TEXTJOIN(\",\",FALSE,SORTBY(SEQUENCE(3),SEQUENCE(3,1,1,0),1,B2:B4,-1))",
            "2,3,1",
        ),
        ("=INDEX(SORT(A2:A4,B2:B4,FALSE),1,1)", "Pear"),
        ("=SUM(IFNA(HSTACK(SEQUENCE(2),SEQUENCE(1)),0))", "4"),
        ("=SUM(IFNA(VSTACK(SEQUENCE(1,2),SEQUENCE(1)),0))", "4"),
        ("=SUM(IFNA(VSTACK(B2:B4,FILTER(B2:B4,B2:B4>99)),0))", "20"),
        ("=SUM(IFNA(HSTACK(FILTER(B2:B4,B2:B4>99),B2:B4),0))", "20"),
        ("=INDEX(SORT(B2:B4,,FALSE),1)", "10"),
        ("=INDEX(SORT(A2:A2,B2:B2,FALSE),1)", "Apple"),
        (
            "=TEXTJOIN(\",\",FALSE,TOCOL(SEQUENCE(2,2),0,TRUE))",
            "1,3,2,4",
        ),
        ("=TEXTJOIN(\",\",FALSE,TOROW(SEQUENCE(2,2)))", "1,2,3,4"),
        ("=ROWS(TOCOL(B2:B5,1))", "3"),
        ("=SUM(TOCOL(SEQUENCE(2)/(SEQUENCE(2)-1),2))", "2"),
        ("=SUM(INDEX(SEQUENCE(3,3),0,2))", "15"),
        ("=SUM(INDEX(SEQUENCE(3,3),2,0))", "15"),
        ("=SUM(INDEX(SEQUENCE(3,3),0,0))", "45"),
        ("=TAKE(SEQUENCE(3),0)", "#VALUE!"),
        ("=DROP(SEQUENCE(3),3)", "#VALUE!"),
        ("=CHOOSECOLS(SEQUENCE(2,2),0)", "#VALUE!"),
        ("=CHOOSEROWS(SEQUENCE(2),3)", "#VALUE!"),
        ("=SORTBY(SEQUENCE(3),SEQUENCE(2))", "#VALUE!"),
    ]);
    let s = sheet(&[("A1", "$3"), ("A2", "50%"), ("B1", "=TAKE(A1:A2,-1)")]);
    assert_eq!(shown(&s, "B1"), "50%");
}

#[test]
fn single_array_results_keep_their_format_and_fill_empty_cells() {
    let s = sheet(&[
        ("A1", "$3"),
        ("A2", "$3"),
        ("B1", "=UNIQUE(A1:A2)"),
        ("C1", "=TRANSPOSE(A1)"),
        ("D1", "TRUE"),
        ("E1", "=SUM(+D1)"),
        ("F1", "0"),
        ("F2", "-0"),
        ("G1", "=ROWS(UNIQUE(F1:F2))"),
        ("H1", "=SEQUENCE(2)"),
        ("I1", "=FILTER(A1:A2+0,A1:A2<1)"),
        ("I2", "=INDEX(A1:A2+0,2)"),
    ]);
    let c = calc(&s);
    for (p, want) in [("B1", "$3.00"), ("C1", "$3.00"), ("E1", "1"), ("G1", "1")] {
        assert_eq!(c.display(&s, pos(p)), want);
    }
    let mut mixed = s.clone();
    mixed.enter(pos("A2"), "50%");
    mixed.restyle(Rect::cell(pos("A2")), |style| {
        style.format = Format::Percent
    });
    assert_eq!(calc(&mixed).display(&mixed, pos("I1")), "50%");
    assert_eq!(calc(&mixed).display(&mixed, pos("I2")), "50%");
    assert_eq!(c.value(pos("H1")), Value::Num(1.0));
    assert_eq!(c.value(pos("H2")), Value::Num(2.0));
}

#[test]
fn unused_grid_branches_do_not_calculate_or_advance_random_numbers() {
    let mut s = sheet(&[("C1", "=SUM(SEQUENCE(2),RAND())")]);
    let mut c = Calc::default();
    c.again(&s, (99, now()));
    let expected = c.value(pos("C1"));
    s.enter(pos("C1"), "=SUM(IFERROR(SEQUENCE(2),RAND()),RAND())");
    c.again(&s, (99, now()));
    assert_eq!(c.value(pos("C1")), expected);
    for r in 0..2000 {
        s.enter(Pos::new(0, r), "1");
        s.enter(Pos::new(1, r), "=IF(FALSE,LET(r,A$1:A$2000,SUM(r)),1)");
    }
    let start = std::time::Instant::now();
    c.run(&s, now());
    eprintln!("2,000 unused range branches: {:?}", start.elapsed());
    assert!((0..2000).all(|r| c.value(Pos::new(1, r)) == Value::Num(1.0)));
}

#[test]
fn functions_match_known_results() {
    check(&[
        ("=SUM(B2:B5)", "20"),
        ("=SUM(B:B)", "20"),
        ("=sum(b2:b4, 5)", "25"),
        ("=AVERAGE(B2:B5)", "6.666666667"),
        ("=COUNT(A1:C5)", "7"),
        ("=COUNTA(A1:C5)", "14"),
        ("=COUNTBLANK(A1:C5)", "1"),
        ("=MEDIAN(C2:C5)", "1.75"),
        ("=MODE(1,2,2,3,3)", "2"),
        ("=STDEV(2,4,4,4,5,5,7,9)", "2.138089935"),
        ("=LARGE(C2:C5,2)", "2"),
        ("=SMALL(C2:C5,2)", "1.5"),
        ("=RANK(7,B2:B5)", "2"),
        ("=SUMPRODUCT(B2:B5,C2:C5)", "26.25"),
        ("=COUNTIF(A2:A5,\"ap*\")", "2"),
        ("=COUNTIF(B2:B5,\">=7\")", "2"),
        ("=COUNTIF(B2:B5,\"\")", "1"),
        ("=SUMIF(A2:A5,\"Pear\",C2:C5)", "2"),
        ("=SUMIF(B2:B5,\">3\")", "17"),
        ("=SUMIFS(B2:B5,A2:A5,\"a*\",C2:C5,\"<1\")", "7"),
        ("=AVERAGEIF(B2:B5,\">3\",C2:C5)", "1.125"),
        ("=MAXIFS(C2:C5,B2:B5,\"<8\")", "1.5"),
        ("=ROUND(1.005,2)", "1.01"),
        ("=ROUND(-2.5,0)", "-3"),
        ("=ROUND(1234.5,-2)", "1200"),
        ("=ROUNDUP(3.141,2)", "3.15"),
        ("=ROUNDDOWN(-3.149,2)", "-3.14"),
        ("=ROUNDUP(1.1*3,1)", "3.3"),
        ("=CEILING(7,5)", "10"),
        ("=CEILING.MATH(-10.2,2)", "-10"),
        ("=CEILING.MATH(-10.2,2,-1)", "-12"),
        ("=FLOOR.MATH(-10.2,2)", "-12"),
        ("=FLOOR.MATH(-10.2,2,1)", "-10"),
        ("=FLOOR(0.3,0.1)=0.3", "TRUE"),
        ("=FLOOR(1000000.2,0.1)=1000000.2", "TRUE"),
        ("=CEILING.MATH(150000.02,0.01)=150000.02", "TRUE"),
        ("=CEILING(SUM(5.9,0.1,-0.1,0.1),0.1)=6", "TRUE"),
        (
            "=TEXT(FLOOR(1735689599999999,1000000),\"0\")",
            "1735689599000000",
        ),
        ("=ROUNDDOWN(99999999999.99,2)=99999999999.99", "TRUE"),
        ("=ROUNDUP(-1000000.2,1)=-1000000.2", "TRUE"),
        ("=TEXT(INT(100000000000000.9),\"0\")", "100000000000000"),
        ("=DAY(FLOOR(DATE(2025,1,1),TIME(0,15,0)))", "1"),
        ("=FLOOR(1,1/3)=1", "TRUE"),
        ("=MOD(DATE(2025,1,1)+TIME(6,30,0),TIME(1,0,0))*48", "1"),
        ("=FLOOR(9007199254740991,0.1)-9007199254740991", "0"),
        ("=QUOTIENT(9007199254740992,1.5)-6004799503160661", "0"),
        ("=QUOTIENT(19999999999.99,20000000000)", "0"),
        ("=MOD(19999999999.99,20000000000)=19999999999.99", "TRUE"),
        ("=MOD(1E23,10)", "0"),
        ("=MOD(0.1234567890123456,1)=0.1234567890123456", "TRUE"),
        ("=CEILING(-0.35,0.1)=-0.3", "TRUE"),
        ("=INT(17356895999.9999)", "17356895999"),
        ("=TEXT(INT(999999999999.9999),\"0\")", "999999999999"),
        ("=ROUNDDOWN(19.99-19.98,2)=0.01", "TRUE"),
        ("=INT(99.9999999999986)", "100"),
        ("=FLOOR(1000000.1+0.1,0.01)=1000000.2", "TRUE"),
        ("=QUOTIENT(28999999.99,100000000*29%)", "0"),
        ("=MOD(28999999.99,100000000*29%)=28999999.99", "TRUE"),
        ("=FLOOR(19999999.99,10000000)", "10000000"),
        ("=CEILING(10000000.01,10000000)", "20000000"),
        ("=DAY(CEILING(DATE(2025,1,1)+4/24+4/24+16/24,1/24))", "2"),
        ("=INT(1735689599999999/1000000)", "1735689599"),
        (
            "=ROUNDDOWN(1735689599999999/1000000,2)=1735689599.99",
            "TRUE",
        ),
        (
            "=QUOTIENT(-1.70141183460469E38,1.0000000000000001E29)<0",
            "TRUE",
        ),
        ("=MOD(1000000000000001*100,10)", "0"),
        ("=ROUNDDOWN(1000000.1+0.2,2)=1000000.3", "TRUE"),
        ("=DAY(FLOOR(DATE(2025,1,1),TIME(0,0,40)))", "1"),
        ("=QUOTIENT(1,1/366)", "366"),
        ("=CEILING(999999999999999.5,0.1)-999999999999999.5", "0"),
        ("=QUOTIENT(144115188075855872,1125899906842624)", "128"),
        ("=QUOTIENT(17.60,17.60/31)", "31"),
        ("=ROUND(MOD(17.60,17.60/31),2)", "0"),
        ("=QUOTIENT(254.43,254.43/31)", "31"),
        ("=ROUND(MOD(22.85,22.85/365),2)", "0"),
        ("=QUOTIENT(5*254.43,254.43/31)", "155"),
        ("=QUOTIENT(TIME(13,15,9),TIME(0,9,49))", "81"),
        ("=FLOOR(5600000000000000,0.7)-5600000000000000", "0"),
        ("=MOD(1E-20,1E305)=1E-20", "TRUE"),
        ("=INT(0.9999999999)", "0"),
        ("=INT(1E-40)", "0"),
        ("=TRUNC(1,-40)", "0"),
        (
            "=FLOOR(SUM(1234567.8,0.03,0.03,0.03),0.01)=1234567.89",
            "TRUE",
        ),
        ("=FLOOR(SUM(0.1,0.2,99.6,0.1),0.1)=100", "TRUE"),
        ("=MOD(0.0000000001,1)=0.0000000001", "TRUE"),
        ("=MOD(6,-3)", "0"),
        ("=MOD(0.3,0.1)=0", "TRUE"),
        ("=MOD(5.5,0.3)=0.1", "TRUE"),
        ("=MOD(5.5,-0.3)=-0.2", "TRUE"),
        ("=QUOTIENT(-0.3,0.1)", "-3"),
        ("=QUOTIENT(0,-3)", "0"),
        ("=ROUNDDOWN(10000000000.5,300)=10000000000.5", "TRUE"),
        ("=ROUNDDOWN(-1289.7,-2)", "-1200"),
        ("=1e309", "#NUM!"),
        ("=INT(-1.5)", "-2"),
        ("=MOD(-3,5)", "2"),
        ("=LOG10(1000)", "3"),
        ("=LOG(8,2)", "3"),
        ("=IF(B2>2,\"yes\",\"no\")", "yes"),
        ("=IF(B2>5,1)", "FALSE"),
        ("=IF(TRUE,,2)", "0"),
        ("=IFS(B2>5,\"a\",B2>1,\"b\")", "b"),
        ("=SWITCH(B2,1,\"x\",3,\"y\",\"z\")", "y"),
        ("=AND(B2>1,B3>1)", "TRUE"),
        ("=OR(B2>5,NOT(TRUE))", "FALSE"),
        ("=ISBLANK(B5)", "TRUE"),
        ("=VLOOKUP(\"pear\",A2:C5,3,FALSE)", "2"),
        ("=HLOOKUP(\"Qty\",A1:C5,3,FALSE)", "10"),
        ("=XLOOKUP(\"Plum\",A2:A5,C2:C5)", "4"),
        ("=XLOOKUP(\"Kiwi\",A2:A5,C2:C5,\"?\")", "?"),
        ("=INDEX(A2:C5,2,3)", "2"),
        ("=INDEX(C2:C5,MATCH(\"Apricot\",A2:A5,0))", "0.25"),
        ("=CHOOSE(2,\"a\",\"b\")", "b"),
        ("=ROW(B7)", "7"),
        ("=COLUMN()", "26"),
        ("=ROWS(A2:C5)*COLUMNS(A2:C5)", "12"),
        ("=CONCAT(A2,\" \",B2)", "Apple 3"),
        ("=TEXTJOIN(\", \",TRUE,A2:A5)", "Apple, Pear, Apricot, Plum"),
        ("=LEFT(A2,2)&RIGHT(A2,1)", "Ape"),
        ("=MID(\"abcdef\",2,3)", "bcd"),
        ("=LEN(\"café\")", "4"),
        ("=PROPER(\"o'neil and SONS\")", "O'Neil And Sons"),
        ("=TRIM(\"  a   b \")", "a b"),
        ("=SUBSTITUTE(\"a-b-c\",\"-\",\"+\")", "a+b+c"),
        ("=FIND(\"P\",\"apPle\")", "3"),
        ("=SEARCH(\"P\",\"apPle\",3)", "3"),
        ("=TEXT(1234.5,\"$#,##0.00\")", "$1,234.50"),
        ("=TEXT(0.256,\"0.0%\")", "25.6%"),
        ("=TEXT(7,\"000\")", "007"),
        (
            "=TEXT(DATE(2026,3,9),\"dddd, mmmm d, yyyy\")",
            "Monday, March 9, 2026",
        ),
        ("=REPT(\"ab\",3)", "ababab"),
        ("=REPT(\"ab\",99999999)", "#VALUE!"),
    ]);
}

#[test]
fn dates_are_serial_numbers() {
    assert_eq!(
        date::serial(1900, 3, 1),
        61.0,
        "the serial Excel and Sheets agree on"
    );
    assert_eq!(date::serial(2024, 2, 29), 45351.0);
    check(&[
        ("=TODAY()", "Dec 21, 2026"),
        ("=NOW()", "Dec 21, 2026 12:00 PM"),
        ("=DATE(2024,2,29)", "Feb 29, 2024"),
        ("=DATE(2025,14,1)", "Feb 1, 2026"),
        ("=EDATE(DATE(2024,1,31),1)", "Feb 29, 2024"),
        ("=EOMONTH(DATE(2023,1,15),1)", "Feb 28, 2023"),
        ("=DATE(2026,12,25)-TODAY()", "4"),
        ("=TODAY()+4", "Dec 25, 2026"),
        ("=WEEKDAY(TODAY())", "2"),
        ("=WEEKDAY(TODAY(),2)", "1"),
        ("=NETWORKDAYS(DATE(2026,12,21),DATE(2027,1,3))", "10"),
        ("=NETWORKDAYS(DATE(2026,12,19),DATE(2026,12,21))", "1"),
        ("=YEAR(TODAY())*100+MONTH(TODAY())", "202612"),
    ]);
}

#[test]
fn fa3_cumulative_payments_require_positive_rate_and_principal() {
    check(&[
        ("=CUMIPMT(0,12,100,1,12,0)", "#NUM!"),
        ("=CUMPRINC(0,12,100,1,12,0)", "#NUM!"),
        ("=CUMIPMT(-0.01,12,100,1,12,0)", "#NUM!"),
        ("=CUMPRINC(-0.01,12,100,1,12,0)", "#NUM!"),
        ("=CUMIPMT(0.01,12,0,1,12,0)", "#NUM!"),
        ("=CUMPRINC(0.01,12,0,1,12,0)", "#NUM!"),
        ("=CUMIPMT(0.01,12,-100,1,12,0)", "#NUM!"),
        ("=CUMPRINC(0.01,12,-100,1,12,0)", "#NUM!"),
        ("=PMT(0,10,1000)", "-$100.00"),
    ]);
}

#[test]
fn fa3_cumulative_timing_accepts_only_zero_or_one() {
    check(&[
        ("=CUMIPMT(0.01,12,100,1,12,2)", "#NUM!"),
        ("=CUMPRINC(0.01,12,100,1,12,2)", "#NUM!"),
        ("=CUMIPMT(0.01,12,100,1,12,-1)", "#NUM!"),
        ("=CUMPRINC(0.01,12,100,1,12,-1)", "#NUM!"),
        ("=CUMIPMT(0.01,12,100,1,12,0.5)", "#NUM!"),
        ("=CUMPRINC(0.01,12,100,1,12,0.5)", "#NUM!"),
        (
            "=TEXT(CUMIPMT(5%/12,360,200000,1,12,0),\"0.000000\")",
            "-9932.988261",
        ),
        (
            "=TEXT(CUMPRINC(5%/12,360,200000,1,12),\"0.000000\")",
            "-2950.730691",
        ),
        ("=TEXT(CUMIPMT(0.01,12,100,1,1,1),\"0.000000\")", "0.000000"),
    ]);
}

#[test]
fn fa3_fixed_depreciation_finishes_a_partial_first_year() {
    check(&[
        ("=TEXT(DB(1000000,100000,6,7,7),\"0.00\")", "15845.10"),
        ("=TEXT(DB(1200,120,1,2,3),\"0.00\")", "627.75"),
        ("=TEXT(DB(1000000,100000,6,1,7),\"0.00\")", "186083.33"),
        ("=TEXT(DB(1000000,100000,6,2,7),\"0.00\")", "259639.42"),
        ("=TEXT(DB(1000000,100000,6,6,7),\"0.00\")", "55841.76"),
        ("=TEXT(DB(1000000,100000,6,6),\"0.00\")", "46722.52"),
        ("=DB(1000000,100000,6,7)", "#NUM!"),
        ("=DB(1000000,100000,6,8,7)", "#NUM!"),
        ("=DB(1200,120,0,1,3)", "#NUM!"),
        ("=DB(1200,120,1,2,0)", "#NUM!"),
    ]);
}

#[test]
fn fa3_search_matches_wildcards_escapes_and_earliest_positions() {
    check(&[
        ("=SEARCH(\"?\",\"cat?\")", "1"),
        ("=SEARCH(\"c?t\",\"xxCat\")", "3"),
        ("=SEARCH(\"a*E\",\"xxapple\")", "3"),
        ("=SEARCH(\"*e\",\"xxapple\")", "1"),
        ("=SEARCH(\"??b\",\"aaab\")", "2"),
        ("=SEARCH(\"a**?b\",\"zaXXb\")", "2"),
        ("=SEARCH(\"~*\",\"x*y\")", "2"),
        ("=SEARCH(\"~?\",\"why?\")", "4"),
        ("=SEARCH(\"~~\",\"x~y\")", "2"),
        ("=SEARCH(\"~\",\"x~y\")", "2"),
        ("=SEARCH(\"~z\",\"x~z\")", "2"),
        ("=SEARCH(\"*\",\"\")", "1"),
        ("=SEARCH(\"*?\",\"\")", "#VALUE!"),
        ("=SEARCH(\"\",\"\")", "1"),
        ("=SEARCH(\"*\",\"abc\",3)", "3"),
        ("=SEARCH(\"a*b\",\"zaaab\",3)", "3"),
        ("=SEARCH(\"?\",\"abc\",4)", "#VALUE!"),
        ("=SEARCH(\"\",\"abc\",4)", "#VALUE!"),
        ("=SEARCH(\"?\",\"abc\",0)", "#VALUE!"),
        ("=SEARCH(\"a*z\",\"abc\")", "#VALUE!"),
    ]);
}

#[test]
fn fa3_search_counts_characters_and_find_stays_literal() {
    check(&[
        ("=SEARCH(\"FÉ\",\"xxCafé\")", "5"),
        ("=SEARCH(\"ς\",\"ΟΣ\")", "2"),
        ("=SEARCH(\"Σ\",\"ος\")", "2"),
        ("=SEARCH(\"Σ\",\"οςσ\")", "2"),
        ("=SEARCH(\"x\",\"İx\")", "2"),
        ("=SEARCH(\"i\",\"İx\")", "1"),
        ("=SEARCH(\"?x\",\"İx\")", "1"),
        ("=SEARCH(\"É?\",\"xxéx\")", "3"),
        ("=SEARCH(\"🙂?\",\"é🙂z\")", "2"),
        ("=FIND(\"🙂\",\"é🙂z\")", "2"),
        ("=FIND(\"*\",\"ab*cd\")", "3"),
        ("=FIND(\"?\",\"ab?cd\")", "3"),
        ("=FIND(\"~?\",\"ab?cd\")", "#VALUE!"),
        ("=FIND(\"A\",\"a\")", "#VALUE!"),
    ]);
}

#[test]
fn fa3_wildcard_literal_runs_keep_unicode_case_matches() {
    check(&[
        ("=SEARCH(\"i\",\"İbrahim\")", "1"),
        ("=SEARCH(\"i*\",\"İbrahim\")", "1"),
        ("=SEARCH(\"i?\",\"İx\")", "1"),
        ("=SEARCH(\"i*\",\"xxİbrahim\")", "3"),
        ("=SEARCH(\"Straße\",\"STRASSE\")", "1"),
        ("=SEARCH(\"Straße*\",\"STRASSE 25\")", "1"),
        ("=SEARCH(\"weiss*\",\"WEIẞ\")", "1"),
        ("=SEARCH(\"weiẞ*\",\"Weiss\")", "1"),
        ("=SEARCH(\"weiss\",\"WEIẞ\")", "1"),
        ("=SEARCH(\"ss?\",\"ẞx\")", "1"),
        ("=SEARCH(\"~?*\",\"é?xyz\")", "2"),
    ]);
}

#[test]
fn fa3_search_rejects_partial_uppercase_expansions() {
    check(&[
        ("=SEARCH(\"s\",\"Weiß\")", "#VALUE!"),
        ("=SEARCH(\"s\",\"WEIẞ\")", "#VALUE!"),
        ("=SEARCH(\"s\",\"Großstadt\")", "5"),
        ("=SEARCH(\"s*\",\"Großstadt\")", "5"),
        ("=SEARCH(\"ss\",\"Sß\")", "2"),
        ("=SEARCH(\"ss\",\"ß\")", "1"),
        ("=SEARCH(\"ss*\",\"Sßx\")", "2"),
        ("=SEARCH(\"s?\",\"ßx\")", "#VALUE!"),
        ("=SEARCH(\"ß?\",\"SSx\")", "1"),
        ("=SEARCH(\"s*\",\"GROẞSTADT\")", "5"),
        ("=SEARCH(\"ss\",\"Sẞ\")", "2"),
    ]);
}

#[test]
fn fa4_clock_rates_are_numbers() {
    check(&[
        ("=TIME(1,30,0)*24*50", "75"),
        ("=24*TIME(1,30,0)*50", "75"),
        ("=DURATION(0,0,1)*2", "2:00:00.000"),
        ("=DURATION(0,0,1)/2", "0:30:00.000"),
    ]);
}

#[test]
fn fa4_clock_and_duration_arithmetic_keep_the_right_units() {
    check(&[
        ("=TIME(2,30,0)-TIME(1,30,0)", "1:00:00.000"),
        ("=TIME(1,30,0)-TIME(2,30,0)", "-1:00:00.000"),
        ("=DURATION(0,0,2)-DURATION(0,0,1)", "1:00:00.000"),
        ("=TIME(2,30,0)-DURATION(0,0,1)", "1:30 AM"),
        ("=DURATION(0,0,2)+TIME(1,30,0)", "3:30 AM"),
        ("=TIME(1,30,0)+DURATION(0,0,2)", "3:30 AM"),
        ("=TIME(1,30,0)+0.5", "1:30 PM"),
    ]);
}

#[test]
fn fa4_calendar_appointments_follow_clock_delays_and_durations() {
    let s = sheet(&[
        ("A2", "09:00"),
        ("B2", "10:30"),
        ("C2", "1/5/2026 12:00"),
        ("D2", "=C2-(B2-A2)"),
        ("E2", "=(B2-A2)+C2"),
        ("F2", "=C2+(B2-A2)"),
    ]);
    let c = calc(&s);
    assert_eq!(c.display(&s, pos("D2")), "Jan 5, 2026 10:30 AM");
    assert_eq!(c.display(&s, pos("E2")), "Jan 5, 2026 1:30 PM");
    assert_eq!(c.display(&s, pos("F2")), "Jan 5, 2026 1:30 PM");
}

#[test]
fn fa4_general_ranges_keep_the_units_of_later_amounts() {
    let mut s = sheet(&[("A1", "2"), ("A2", "$3"), ("B1", "=SUM(A1:A2)")]);
    s.restyle(Rect::cell(pos("A1")), |s| {
        s.format = Format::Custom(pattern::Pattern::new("General"))
    });
    assert_eq!(calc(&s).display(&s, pos("B1")), "$5.00");
}

#[test]
fn fa4_general_is_neutral_in_conditional_and_selection_totals() {
    let mut s = sheet(&[
        ("A2", "Lee"),
        ("A3", "Lee"),
        ("B2", "0"),
        ("B3", "1:30:00"),
        ("C1", "=IFERROR(AVERAGEIF(A2:A3,\"Lee\",B2:B3),0)"),
    ]);
    s.restyle(Rect::cell(pos("B2")), |s| {
        s.format = Format::Custom(pattern::Pattern::new("General"))
    });
    s.restyle(Rect::cell(pos("B3")), |s| {
        s.format = Format::Custom(pattern::Pattern::new("[h]:mm:ss"))
    });
    let c = calc(&s);
    let selected = c.summary(rect("B2:B3"));
    assert_eq!(
        [
            c.display(&s, pos("C1")),
            value::display(&Value::Num(selected.sum), selected.format, None)
        ],
        ["0:45:00", "1:30:00"]
    );
}

#[test]
fn loan_functions_match_published_figures() {
    // A 30-year, $400,000 mortgage at 6.5%.
    check(&[
        ("=PMT(6.5%/12,360,400000)", "-$2,528.27"),
        ("=PMT(0,10,1000)", "-$100.00"),
        ("=FV(5%,10,-100)", "$1,257.79"),
        ("=PV(5%,10,-100)", "$772.17"),
        ("=NPV(10%,-10000,3000,4200,6800)", "$1,188.44"),
    ]);
}

#[test]
fn let_names_values_for_the_rest_of_the_formula() {
    check(&[
        ("=LET(x,5,x*2)", "10"),
        ("=LET(net,B2*C2,tax,net*20%,net+tax)", "5.4"),
        // A range stays one, also through another LET.
        ("=LET(qty,B2:B4,SUM(qty)/COUNT(qty))", "6.666666667"),
        ("=SUM(LET(a,B2:B3,a),1)", "14"),
        ("=VLOOKUP(\"Pear\",LET(all,A2:C5,all),2,FALSE)", "10"),
        // The nearest one counts, and only where it was given.
        ("=LET(x,1,LET(x,x+1,x*10)+x)", "21"),
        ("=LET(x,1,2)+x", "#NAME?"),
        ("=LET(a,b,b,1,a)", "#NAME?"),
        // Names can be those of functions, and any letters.
        ("=LET(sum,3,SUM(sum,sum))", "6"),
        ("=LET(größe,3,Größe^2)", "9"),
        ("=LET(empty,,empty+1)", "1"),
        ("=LET(x,1/0,IFERROR(x,\"none\"))", "none"),
        ("=LET(x,1/0,2)", "2"),
        // What isn't a name with a value.
        ("=LET(x,1)", "#VALUE!"),
        ("=LET(A1,1,A1)", "#VALUE!"),
        ("=LET()", "#VALUE!"),
        ("=nothing+1", "#NAME?"),
    ]);
    // Money stays money.
    let s = sheet(&[
        ("A1", "$1,200"),
        ("A2", "=LET(rent,A1,months,12,rent*months)"),
        ("A3", "=LET(all,A1:A2,MAX(all))"),
        ("A4", "=LET(share,12%,share)"),
        ("C1", "Apple"),
        ("D1", "$12"),
        (
            "A5",
            "=LET(all,LET(own,C1:D1,own),col,2,VLOOKUP(\"Apple\",all,col,FALSE))",
        ),
    ]);
    let all = ["A2", "A3", "A4", "A5"].map(|p| shown(&s, p));
    assert_eq!(all, ["$14,400.00", "$14,400.00", "12%", "$12.00"]);
}

#[test]
fn names_that_let_gives_are_found_while_typing() {
    let given = |src: &str| parse::given(src).join(" ");
    assert_eq!(given("LET(rate, B1, months, 12, rate*mo"), "rate months");
    assert_eq!(given("SUM(LET(a,1,LET(b,2,a+b)),IF(c,d,LET(e,"), "a b e");
    // Values, results and names still being typed.
    assert_eq!(given("LET(a,b,c"), "a");
    assert_eq!(given("IF(a,b,c)"), "");
}

#[test]
fn probabilities_cover_continuous_and_counting_distributions() {
    for (formula, expected) in [
        ("=GAMMA.DIST(2,2,2,TRUE)", 1.0 - 2.0 / std::f64::consts::E),
        ("=GAMMA.DIST(2,2,2,FALSE)", 0.5 / std::f64::consts::E),
        ("=GAMMA.INV(0.5,1,2)", 2.0 * 2.0_f64.ln()),
        ("=BETA.DIST(0.5,2,2,TRUE)", 0.5),
        ("=BETA.DIST(20,2,2,FALSE,10,30)", 0.075),
        ("=BETA.INV(0.5,2,2,10,30)", 20.0),
        ("=BETA.INV(1,2,2)", 1.0),
        ("=BINOM.DIST(2,4,0.5,FALSE)", 0.375),
        ("=BINOM.DIST(2,4,0.5,TRUE)", 0.6875),
        ("=POISSON.DIST(2,2,TRUE)", 5.0 * (-2.0_f64).exp()),
        ("=POISSON.DIST(0,0,FALSE)", 1.0),
        ("=EXPON.DIST(2,0.5,TRUE)", 1.0 - 1.0 / std::f64::consts::E),
        ("=EXPON.DIST(1e-200,1,TRUE)", 1e-200),
        ("=LOGNORM.DIST(1,0,1,TRUE)", 0.5),
        (
            "=LOGNORM.DIST(1,0,1,FALSE)",
            1.0 / std::f64::consts::TAU.sqrt(),
        ),
        ("=LOGNORM.INV(0.5,0,1)", 1.0),
        ("=WEIBULL.DIST(2,2,2,TRUE)", 1.0 - 1.0 / std::f64::consts::E),
        ("=NEGBINOM.DIST(2,3,0.5,FALSE)", 0.1875),
        ("=NEGBINOM.DIST(2,3,0.5,TRUE)", 0.5),
        ("=HYPGEOM.DIST(1,2,2,4,FALSE)", 2.0 / 3.0),
        ("=HYPGEOM.DIST(1,2,2,4,TRUE)", 5.0 / 6.0),
        ("=BETADIST(20,2,2,10,30)", 0.5),
        ("=BETAINV(0.5,2,2,10,30)", 20.0),
        ("=BINOMDIST(2,4,0.5,FALSE)", 0.375),
        ("=GAMMADIST(2,2,2,FALSE)", 0.5 / std::f64::consts::E),
        ("=GAMMAINV(0.5,1,2)", 2.0 * 2.0_f64.ln()),
        ("=EXPONDIST(2,0.5,TRUE)", 1.0 - 1.0 / std::f64::consts::E),
        ("=HYPGEOMDIST(1,2,2,4)", 2.0 / 3.0),
        ("=LOGINV(0.5,0,1)", 1.0),
        ("=LOGNORMDIST(1,0,1)", 0.5),
        ("=NEGBINOMDIST(2,3,0.5)", 0.1875),
        ("=POISSON(2,2,TRUE)", 5.0 * (-2.0_f64).exp()),
        ("=WEIBULL(2,2,2,FALSE)", 1.0 / std::f64::consts::E),
        ("=BETA.INV(BETA.DIST(0.25,0.2,2.6,TRUE),0.2,2.6)", 0.25),
        ("=BETA.DIST(BETA.INV(1,2,2,0.3,0.9),2,2,TRUE,0.3,0.9)", 1.0),
    ] {
        let s = sheet(&[("A1", formula)]);
        let Value::Num(actual) = calc(&s).value(pos("A1")) else {
            panic!("{formula}");
        };
        assert!(
            (actual - expected).abs() <= expected.abs().max(1e-300) * 2e-10,
            "{formula}: {actual}"
        );
    }
}

#[test]
fn probabilities_reject_bad_parameters_and_propagate_cell_errors() {
    check(&[
        ("=GAMMA.DIST(1,0,1,TRUE)", "#NUM!"),
        ("=GAMMA.INV(1,2,2)", "#NUM!"),
        ("=BETA.DIST(2,2,2,TRUE)", "#NUM!"),
        ("=BETA.DIST(0.5,2,2,TRUE,1,0)", "#NUM!"),
        ("=BETADIST(0.5,2,2)", "0.5"),
        ("=LOGNORMDIST(1,0,1,TRUE)", "#VALUE!"),
        ("=NEGBINOMDIST(2,3,0.5,TRUE)", "#VALUE!"),
        ("=LOGNORM.DIST(0,0,1,TRUE)", "#NUM!"),
        ("=BINOM.DIST(5,4,0.5,FALSE)", "#NUM!"),
        ("=BINOM.DIST(1,2,2,TRUE)", "#NUM!"),
        ("=BINOM.DIST(37,75,50%,TRUE)>=50%", "TRUE"),
        ("=NEGBINOM.DIST(37,38,50%,TRUE)>=50%", "TRUE"),
        ("=HYPGEOM.DIST(0,3,3,4,FALSE)", "#NUM!"),
        ("=HYPGEOM.DIST(0,,3,20,TRUE)", "#NUM!"),
        ("=HYPGEOMDIST(0,2,0,20)", "#NUM!"),
        ("=POISSON.DIST(-1,1,TRUE)", "#NUM!"),
        ("=NEGBINOM.DIST(2,0,0.5,TRUE)", "#NUM!"),
        ("=NEGBINOM.DIST(2,3,0,\"no\")", "#VALUE!"),
        ("=EXPON.DIST(1,0,TRUE)", "#NUM!"),
        ("=WEIBULL.DIST(1,1,1,1/0)", "#DIV/0!"),
        ("=GAMMA.DIST(\"no\",1,1,TRUE)", "#VALUE!"),
        ("=BETA.INV(0,2,2,10,30)", "10"),
    ]);
    let s = sheet(&[("A1", "=HYPGEOM.DIST(0,A2,3,20,TRUE)"), ("A3", "20")]);
    assert_eq!(
        calc(&s).value(pos("A1")),
        Value::Err(super::value::ErrorKind::Num)
    );
}

#[test]
fn distributions_chi_f_match_probabilities_densities_and_inverses() {
    for (formula, expected) in [
        ("=CHISQ.DIST(2,2,TRUE)", 0.6321205588285577),
        ("=CHISQ.DIST(2,2,FALSE)", 0.18393972058572117),
        ("=CHISQ.DIST.RT(2,2)", 0.36787944117144233),
        ("=CHISQ.INV(0.5,2)", 1.3862943611198906),
        ("=CHISQ.INV.RT(0.5,2)", 1.3862943611198906),
        ("=F.DIST(1,1,1,TRUE)", 0.5),
        ("=F.DIST(1,1,1,FALSE)", 0.15915494309189535),
        ("=F.DIST.RT(1,1,1)", 0.5),
        ("=F.DIST.RT(50,2,200)", (2.0_f64 / 3.0).powi(100)),
        ("=F.INV.RT(F.DIST.RT(50,2,200),2,200)", 50.0),
        ("=F.INV(0.75,1,1)", 5.82842712474619),
        ("=F.INV.RT(0.25,1,1)", 5.82842712474619),
        (
            "=F.INV.RT(0.99999999,1,10)",
            10.0 * ((1.0 - 0.99999999_f64) * 128.0 / 315.0).powi(2),
        ),
        ("=F.DIST.RT(F.INV.RT(0.99999999,1,10),1,10)", 0.99999999),
        ("=CHISQ.DIST(2e-200,2,TRUE)", 1e-200),
        ("=CHISQ.INV(1e-200,2)", 2e-200),
        ("=CHIDIST(2,2)", 0.36787944117144233),
        ("=CHIINV(0.5,2)", 1.3862943611198906),
        ("=FDIST(1,1,1)", 0.5),
        ("=FINV(0.25,1,1)", 5.82842712474619),
    ] {
        let s = sheet(&[("A1", formula)]);
        let Value::Num(actual) = calc(&s).value(pos("A1")) else {
            panic!("{formula}");
        };
        assert!(
            (actual - expected).abs() <= expected.abs().max(1e-300) * 2e-11,
            "{formula}: {actual}"
        );
    }
}

#[test]
fn distributions_chi_f_tests_use_arrays_and_reject_bad_inputs() {
    check(&[
        ("=F.TEST(SEQUENCE(3),SEQUENCE(3,1,2,2))", "0.4"),
        ("=FTEST(SEQUENCE(3),SEQUENCE(3,1,2,2))", "0.4"),
        (
            "=CHISQ.TEST(SEQUENCE(3,1,10,10),SEQUENCE(3,1,20,0))",
            "0.006737946999",
        ),
        (
            "=CHITEST(SEQUENCE(3,1,10,10),SEQUENCE(3,1,20,0))",
            "0.006737946999",
        ),
        ("=CHISQ.DIST(-1,2,TRUE)", "#NUM!"),
        ("=CHISQ.DIST(1,0,TRUE)", "#NUM!"),
        ("=CHISQ.DIST(\"no\",2,TRUE)", "#VALUE!"),
        ("=F.DIST(1,1,1)", "#VALUE!"),
        ("=F.DIST(1,1,0,TRUE)", "#NUM!"),
        ("=CHISQ.INV(1,2)", "#NUM!"),
        ("=CHISQ.INV(0,2)", "0"),
        ("=F.INV.RT(1,1,1)", "0"),
        ("=F.TEST(1,2)", "#DIV/0!"),
        ("=F.TEST(SEQUENCE(3,1,1,0),SEQUENCE(3))", "#DIV/0!"),
        ("=CHISQ.TEST(SEQUENCE(2),SEQUENCE(3))", "#N/A"),
        ("=CHISQ.TEST(SEQUENCE(2),SEQUENCE(2,1,0,0))", "#DIV/0!"),
        ("=F.DIST(1/0,1,1,TRUE)", "#DIV/0!"),
    ]);
}

#[test]
fn everyday_math_pairs_series_and_repeated_choices_follow_real_arguments() {
    check(&[
        ("=SUMX2MY2(SEQUENCE(3),SEQUENCE(3,1,2))", "-15"),
        ("=SUMX2PY2(SEQUENCE(3),SEQUENCE(3,1,2))", "43"),
        ("=SUMXMY2(SEQUENCE(3),SEQUENCE(3,1,2))", "3"),
        ("=SERIESSUM(2,0,1,SEQUENCE(3))", "17"),
        ("=MULTINOMIAL(SEQUENCE(3))", "60"),
        ("=COMBINA(5,3)", "35"),
        ("=COMBINA(0,0)", "1"),
        ("=PERMUTATIONA(3,2)", "9"),
        ("=FACTDOUBLE(5)", "15"),
        ("=FACTDOUBLE(0)", "1"),
        ("=FACTDOUBLE(1000000)", "#NUM!"),
        ("=FACTDOUBLE(-0.1)", "#NUM!"),
        ("=COMBINA(-1,2)", "#NUM!"),
        ("=SUMXMY2(SEQUENCE(2),SEQUENCE(3))", "#N/A"),
        ("=SUMXMY2(1,NA())", "#N/A"),
        ("=SERIESSUM(2,0,1,1/0)", "#DIV/0!"),
        ("=PERMUTATIONA(2,1,3)", "#VALUE!"),
        ("=MULTINOMIAL(1,-1)", "#NUM!"),
        ("=MULTINOMIAL(1,1E20)", "#NUM!"),
        ("=SUMX2MY2(100000001,100000000)", "200000001"),
    ]);
    let mut s = sheet(&[
        ("A1", "1"),
        ("A3", "no"),
        ("B1", "2"),
        ("B2", "2"),
        ("B3", "3"),
        ("C1", "=SUMXMY2(A1:A3,B1:B3)"),
    ]);
    assert_eq!(calc(&s).value(pos("C1")), Value::Num(1.0));
    s.enter(pos("A2"), "=NA()");
    assert_eq!(
        calc(&s).value(pos("C1")),
        Value::Err(super::value::ErrorKind::NA)
    );
    let s = sheet(&[
        ("A1", "1"),
        ("A2", "2"),
        ("A3", "3"),
        ("B365", "0"),
        ("C1", "=SERIESSUM(10,0,1,A:A)"),
    ]);
    assert_eq!(calc(&s).value(pos("C1")), Value::Num(321.0));
}

#[test]
fn everyday_math_reciprocal_angles_have_values_and_domain_errors() {
    let mut filled = sheet(&[
        ("A1", "0"),
        ("A2", "=A1+RADIANS(0.5)"),
        ("B1", "=SEC(A181)"),
    ]);
    filled.fill(rect("A2"), rect("A3:A181"));
    assert_eq!(
        calc(&filled).value(pos("B1")),
        Value::Err(super::value::ErrorKind::Div0)
    );
    for (formula, expected) in [
        ("=SEC(0)", 1.0),
        ("=SECH(0)", 1.0),
        ("=CSC(PI()/2)", 1.0),
        ("=COT(PI()/4)", 1.0),
        ("=CSCH(1)", 1.0 / 1.0_f64.sinh()),
        ("=COTH(1)", 1.0 / 1.0_f64.tanh()),
        ("=ASEC(1)", 0.0),
        ("=ACSC(1)", std::f64::consts::FRAC_PI_2),
        ("=ACOT(-1)", 3.0 * std::f64::consts::FRAC_PI_4),
        ("=ACOTH(2)", 3.0_f64.ln() / 2.0),
        ("=ASECH(1)", 0.0),
        ("=ACSCH(1)", 1.0_f64.asinh()),
        ("=CSC(1e-20)", 1e20),
    ] {
        let s = sheet(&[("A1", formula)]);
        let Value::Num(n) = calc(&s).value(pos("A1")) else {
            panic!("{formula}");
        };
        assert!((n - expected).abs() < 1e-12, "{formula}: {n}");
    }
    check(&[
        ("=CSC(0)", "#DIV/0!"),
        ("=COT(0)", "#DIV/0!"),
        ("=ACOTH(1)", "#NUM!"),
        ("=ASECH(0)", "#NUM!"),
        ("=ACSC(0.5)", "#NUM!"),
        ("=SEC(1/0)", "#DIV/0!"),
        ("=SEC(RADIANS(90))", "#DIV/0!"),
        ("=SEC(RADIANS(150)-RADIANS(60))", "#DIV/0!"),
        ("=SEC(RADIANS(990))", "#DIV/0!"),
        ("=SEC(RADIANS(2070)-RADIANS(1980))", "#DIV/0!"),
        ("=ISERROR(SEC(1E15))", "FALSE"),
        ("=COMBINA(2,1E20)", "#NUM!"),
        ("=CSC(PI())", "#DIV/0!"),
        ("=COT(PI())", "#DIV/0!"),
    ]);
}

#[test]
fn reference_totals_reuse_statistics_and_check_options_and_errors() {
    check(&[
        ("=AGGREGATE(1,6,SEQUENCE(3))", "2"),
        ("=AGGREGATE(2,6,SEQUENCE(3))", "3"),
        ("=AGGREGATE(4,6,SEQUENCE(3))", "3"),
        ("=AGGREGATE(5,6,SEQUENCE(3))", "1"),
        ("=AGGREGATE(6,6,SEQUENCE(3))", "6"),
        ("=AGGREGATE(7,6,SEQUENCE(3))", "1"),
        ("=AGGREGATE(9,6,SEQUENCE(3))", "6"),
        ("=AGGREGATE(10,6,SEQUENCE(3))", "1"),
        ("=AGGREGATE(12,6,SEQUENCE(3))", "2"),
        ("=AGGREGATE(13,6,SEQUENCE(3))", "#N/A"),
        ("=AGGREGATE(14,6,SEQUENCE(3),2)", "2"),
        ("=AGGREGATE(15,6,SEQUENCE(3),2)", "2"),
        ("=AGGREGATE(16,6,SEQUENCE(3),0.5)", "2"),
        ("=AGGREGATE(17,6,SEQUENCE(3),3)", "2.5"),
        ("=AGGREGATE(18,6,SEQUENCE(3),0.5)", "2"),
        ("=AGGREGATE(19,6,SEQUENCE(3),2)", "2"),
        ("=SUBTOTAL(99,A2:A3)", "#VALUE!"),
        ("=SUBTOTAL(9,SEQUENCE(3))", "#VALUE!"),
        ("=SUBTOTAL(9,#REF!)", "#REF!"),
        ("=AGGREGATE(9,8,1)", "#VALUE!"),
        ("=AGGREGATE(14,6,SEQUENCE(3))", "#VALUE!"),
    ]);
    let s = sheet(&[
        ("A1", "1"),
        ("A2", "=NA()"),
        ("A3", "3"),
        ("B1", "=AGGREGATE(9,6,A1:A3)"),
        ("B2", "=AGGREGATE(9,4,A1:A3)"),
        ("B3", "=AGGREGATE(2,4,A1:A3)"),
        ("B4", "=AGGREGATE(3,4,A1:A3)"),
    ]);
    let c = calc(&s);
    for (at, n) in [("B1", 4.0), ("B3", 2.0), ("B4", 3.0)] {
        assert_eq!(c.value(pos(at)), Value::Num(n));
    }
    assert_eq!(c.value(pos("B2")), Value::Err(super::value::ErrorKind::NA));
    let s = sheet(&[
        ("A1", "Sales"),
        ("A2", "$2"),
        ("A3", "$3"),
        ("B1", "=SUBTOTAL(109,A1:A3)"),
        ("B2", "=SUBTOTAL(102,A1:A3)"),
    ]);
    let mut c = calc(&s);
    assert_eq!(c.display(&s, pos("B1")), "$5.00");
    assert_eq!(c.display(&s, pos("B2")), "2");
    c.references.rows = vec![(rect("A1:A3"), Default::default(), vec![false, true, true])];
    c.update(&s, &[], 46000.0);
    assert_eq!(c.display(&s, pos("B1")), "$0.00");
}

#[test]
fn reference_totals_exclude_filtered_hidden_and_nested_cells_in_partial_calculation() {
    let mut s = sheet(&[
        ("A1", "2"),
        ("A2", "4"),
        ("A5", "6"),
        ("A6", "=SUBTOTAL(9,A1:A2)"),
        ("B1", "=SUBTOTAL(9,A1:A6)"),
        ("B2", "=SUBTOTAL(109,A1:A6)"),
        ("B3", "=AGGREGATE(9,4,A1:A6)"),
        ("B4", "=AGGREGATE(9,0,A1:A6)"),
        ("B5", "=AGGREGATE(9,5,A1:A6)"),
    ]);
    let mut c = Calc::default();
    c.references.rows = vec![(
        rect("A1:A6"),
        [1].into_iter().collect(),
        vec![false, false, false, false, true, false],
    )];
    c.run(&s, 46000.0);
    for (at, n) in [
        ("B1", 6.0),
        ("B2", 2.0),
        ("B3", 12.0),
        ("B4", 6.0),
        ("B5", 8.0),
    ] {
        assert_eq!(c.value(pos(at)), Value::Num(n), "{at}");
    }
    s.enter(pos("A2"), "10");
    c.update(&s, &[pos("A2")], 46000.0);
    assert_eq!(c.value(pos("B1")), Value::Num(12.0));
    assert_eq!(c.value(pos("B2")), Value::Num(2.0));
    c.references.rows[0].1.insert(0);
    c.update(&s, &[], 46000.0);
    assert_eq!(c.value(pos("B2")), Value::Num(0.0));
}

#[test]
fn durations_international_workdays_use_weekend_codes_masks_and_holidays() {
    check(&[
        ("=NETWORKDAYS.INTL(46027,46031)", "5"),
        ("=NETWORKDAYS.INTL(46031,46027)", "-5"),
        ("=NETWORKDAYS.INTL(46027,46031,7)", "4"),
        ("=NETWORKDAYS.INTL(46027,46033,\"0000000\")", "7"),
        ("=NETWORKDAYS.INTL(46027,46033,\"1111111\")", "0"),
        ("=NETWORKDAYS.INTL(46027,46031,1,46027)", "4"),
        ("=N(WORKDAY.INTL(46027,5))", "46034"),
        ("=N(WORKDAY.INTL(46027,4,7))", "46033"),
        ("=N(WORKDAY.INTL(46031,1,11))", "46032"),
        ("=N(WORKDAY.INTL(46027,-1))", "46024"),
        ("=N(WORKDAY.INTL(46027.9,1.9))", "46028"),
        ("=N(WORKDAY.INTL(46027,1,1,46028))", "46029"),
        ("=N(WORKDAY.INTL(46027,0))", "46027"),
        ("=NETWORKDAYS.INTL(46027,46031,\"111\")", "#VALUE!"),
        ("=WORKDAY.INTL(46027,1,\"1111111\")", "#VALUE!"),
        ("=NETWORKDAYS.INTL(46027,46031,8)", "#NUM!"),
        ("=WORKDAY.INTL(46027,1,1,1/0)", "#DIV/0!"),
    ]);
}

#[test]
fn durations_build_convert_and_preserve_long_signed_subsecond_spans() {
    check(&[
        ("=DURATION()", "0:00:00.000"),
        ("=DURATION(0,1,2,3,4,5)", "26:03:04.005"),
        ("=DURATION(0,0,0,90)", "1:30:00.000"),
        ("=DURATION(0,0,-2)", "-2:00:00.000"),
        ("=DUR2DAYS(DURATION(1,2))", "9"),
        ("=DUR2HOURS(DURATION(0,1,2))", "26"),
        ("=DUR2MINUTES(DURATION(0,0,1,0.5))", "60.5"),
        ("=DUR2SECONDS(DURATION(0,0,0,0,1,500))", "1.5"),
        ("=DUR2MILLISECONDS(DURATION(0,0,0,0,1,500))", "1500"),
        ("=DUR2WEEKS(DURATION(2))", "2"),
        ("=STRIPDURATION(DURATION(0,1))", "1"),
        ("=DURATION(0,0,1/0)", "#DIV/0!"),
        ("=DURATION(\"soon\")", "#VALUE!"),
        ("=DURATION(1,2,3,4,5,6,7)", "#VALUE!"),
        ("=DUR2DAYS()", "#VALUE!"),
        ("=DUR2HOURS(1,2)", "#VALUE!"),
    ]);
    for seconds in [0.001, 1.001, -0.001, 90061.125] {
        let s = sheet(&[("A1", &format!("=DUR2SECONDS(DURATION(0,0,0,0,{seconds}))"))]);
        let Value::Num(n) = calc(&s).value(pos("A1")) else {
            panic!("not a duration");
        };
        assert!((n - seconds).abs() < seconds.abs() * 1e-12);
    }
}

#[test]
fn regex_replacement_preserves_captures_dollars_and_empty_matches() {
    check(&[
        (
            r#"=REGEXREPLACE("Doe, Jane; Roe, Jill","(\w+),\s*(\w+)","$2 $1")"#,
            "Jane Doe; Jill Roe",
        ),
        (r#"=REGEXREPLACE("café-42","(\d+)","$1x")"#, "café-42x"),
        (r#"=REGEXREPLACE("a12 b3","\d+","[$0]")"#, "a[12] b[3]"),
        (r#"=REGEXREPLACE("1-2","(\d)","$$$1")"#, "$1-$2"),
        (
            r#"=REGEXREPLACE("123456789","(1)(2)(3)(4)(5)(6)(7)(8)(9)","$9$1")"#,
            "91",
        ),
        (r#"=REGEXREPLACE("ab","","-")"#, "-a-b-"),
        (r#"=REGEXREPLACE("aba","a*","x")"#, "xbx"),
        (r#"=REGEXREPLACE("abc","^|$","!")"#, "!abc!"),
        (r#"=REGEXREPLACE("abc","\d+","x")"#, "abc"),
        (r#"=REGEXREPLACE("a","a","$9")"#, "#VALUE!"),
        (r#"=REGEXREPLACE("a","(a)","$10")"#, "#VALUE!"),
        (r#"=REGEXREPLACE("a","a",1/0)"#, "#DIV/0!"),
        (r#"=REGEXREPLACE("a","a")"#, "#VALUE!"),
        (
            r#"=REGEXREPLACE(REPT("a",1200),".",REPT("b",1000))"#,
            "#VALUE!",
        ),
    ]);
}

#[test]
fn regex_replacement_counted_patterns_are_bounded_and_select_expected_text() {
    check(&[
        (
            r#"=REGEXREPLACE("Alexandra Elizabeth Montgomery","([^,]{1,100}), (.+)","$2 $1")"#,
            "Alexandra Elizabeth Montgomery",
        ),
        (
            r#"=REGEXREPLACE("Montgomery, Alexandra Elizabeth","([^,]{1,100}), (.+)","$2 $1")"#,
            "Alexandra Elizabeth Montgomery",
        ),
        (r#"=REGEXMATCH("ID-204","^ID-\d{3}$")"#, "TRUE"),
        (r#"=REGEXMATCH("ID-2040","^ID-\d{3}$")"#, "FALSE"),
        (r#"=REGEXEXTRACT("aaab","a{2,4}?")"#, "aa"),
        (r#"=REGEXEXTRACT("aaab","a{2,4}")"#, "aaa"),
        (r#"=REGEXEXTRACT("aaaa","a{2,}")"#, "aaaa"),
        (r#"=REGEXEXTRACT("aaaa","a{2,}?")"#, "aa"),
        (r#"=REGEXEXTRACT("b","a{0}")"#, ""),
        (r#"=REGEXREPLACE("ababab","(ab){2,3}","<$1>")"#, "<ab>"),
        (r#"=REGEXMATCH("a","a{3,2}")"#, "#VALUE!"),
        (r#"=REGEXMATCH("a","a{}")"#, "#VALUE!"),
    ]);
    for formula in [
        r#"=REGEXMATCH("a","a{1001}")"#,
        r#"=REGEXMATCH("a","(?:abcde){1000}")"#,
        r#"=REGEXREPLACE(REPT("a",1000),"a{1000}b","x")"#,
    ] {
        let s = sheet(&[("A1", formula)]);
        assert_eq!(
            calc(&s).value(pos("A1")),
            Value::Err(super::value::ErrorKind::Limit)
        );
    }
}

#[test]
fn regex_functions_match_and_capture_everyday_text() {
    check(&[
        (
            r#"=REGEXMATCH("Order-204","^(?:Order|Invoice)-\d\d\d$")"#,
            "TRUE",
        ),
        (r#"=REGEXMATCH("no","(?i)^(YES|NO)$")"#, "TRUE"),
        (r#"=REGEXMATCH("notable","\bnot\b")"#, "FALSE"),
        (r#"=REGEXMATCH("café 42","\b\d+\b")"#, "TRUE"),
        (r#"=REGEXMATCH("Été","(?i)^été$")"#, "TRUE"),
        (r#"=REGEXMATCH("José","(?i)^[A-ZÀ-ß]+$")"#, "TRUE"),
        (r#"=REGEXMATCH("JOSÉ","(?i)^[A-ZÀ-ß]+$")"#, "TRUE"),
        (r#"=REGEXMATCH("ß","(?i)^[a-z]+$")"#, "FALSE"),
        (r#"=REGEXMATCH("K","(?i)^[A-Z]$")"#, "TRUE"),
        (r#"=REGEXEXTRACT("café-42","café-(\d+)")"#, "42"),
        (
            r#"=REGEXEXTRACT("<a>first</a><a>last</a>","<a>(.*?)</a>")"#,
            "first",
        ),
        (
            r#"=REGEXEXTRACT("<a>first</a><a>last</a>","<a>(.*)</a>")"#,
            "first</a><a>last",
        ),
        (r#"=REGEXEXTRACT("abc","[0-9]+")"#, "#N/A"),
        (r#"=REGEXEXTRACT("cat","(c)(at)")"#, "#VALUE!"),
        (r#"=REGEXMATCH("","^$")"#, "TRUE"),
        (r#"=REGEXMATCH("a_b 5","^[\w ]+$")"#, "TRUE"),
    ]);
}

#[test]
fn regex_functions_refuse_bad_syntax_and_bound_expensive_calculation() {
    check(&[
        (r#"=REGEXMATCH("a","[")"#, "#VALUE!"),
        (r#"=REGEXMATCH("a","[z-a]")"#, "#VALUE!"),
        (r#"=REGEXMATCH("ID-42","^ID-[[:digit:]]+$")"#, "#VALUE!"),
        (r#"=REGEXMATCH("ID-d]","^ID-[[:digit:]]+$")"#, "#VALUE!"),
        (
            r#"=REGEXMATCH("+1-202-555-0100","^[+-[:digit:]]+$")"#,
            "#VALUE!",
        ),
        (r#"=REGEXMATCH("a","a{3,2}")"#, "#VALUE!"),
        (r#"=REGEXMATCH("a","^*")"#, "#VALUE!"),
        (r#"=REGEXMATCH("aa","(a)\1")"#, "#VALUE!"),
        (r#"=REGEXMATCH("a","(?=a)")"#, "#VALUE!"),
        (r#"=REGEXMATCH("a")"#, "#VALUE!"),
        (r#"=REGEXMATCH(1/0,"a")"#, "#DIV/0!"),
        (r#"=REGEXMATCH(REPT("a",1000)&"b","^(a+)+$")"#, "FALSE"),
        (r#"=REGEXMATCH("a","(a?)*")"#, "TRUE"),
    ]);
    for formula in [
        r#"=REGEXMATCH(REPT("a",1000),"a*a*a*b")"#.to_owned(),
        format!(
            "=REGEXMATCH(\"a\",\"{}a{}\")",
            "(?:".repeat(33),
            ")".repeat(33)
        ),
    ] {
        let s = sheet(&[("A1", &formula)]);
        assert_eq!(
            calc(&s).value(pos("A1")),
            Value::Err(super::value::ErrorKind::Limit)
        );
    }
}

#[test]
fn every_listed_function_is_implemented() {
    assert!(
        FUNCTIONS.windows(2).all(|w| w[0].name < w[1].name),
        "autocomplete lists are in order"
    );
    let missing: Vec<_> = FUNCTIONS
        .iter()
        .map(|f| f.name)
        .filter(|n| show(&format!("={n}(1,1,1)")) == "#NAME?")
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn statistics_match_reference_values() {
    let mut s = sheet(&[
        ("A7", "text"),
        ("B7", "1000"),
        ("A8", "1000"),
        ("B9", "1000"),
    ]);
    for (r, n) in [1, 2, 3, 4, 5, 6].iter().enumerate() {
        s.enter(Pos::new(0, r as u32), &n.to_string());
        s.enter(Pos::new(1, r as u32), &(2 * n).to_string());
        s.enter(Pos::new(2, r as u32), &[1, 2, 2, 3, 3, 4][r].to_string());
    }
    // Excel examples, normal tables, and exact uniform, Cauchy and t(3) identities.
    for (formula, expected) in [
        ("=PEARSON(A1:A9,B1:B9)", 1.0),
        ("=RSQ(A1:A6,B1:B6)", 1.0),
        ("=STEYX(C1:C4,A1:A4)", 0.31622776601683794),
        ("=COVARIANCE.P(A1:A9,B1:B9)", 35.0 / 6.0),
        ("=COVARIANCE.S(A1:A9,B1:B9)", 7.0),
        ("=COVAR(A1:A6,B1:B6)", 35.0 / 6.0),
        ("=TRIMMEAN(A1:A6,0.5)", 3.5),
        ("=DEVSQ(A1:A6)", 17.5),
        ("=SKEW(C1:C3)", -1.7320508075688772),
        ("=KURT(A1:A6)", -1.2),
        ("=STANDARDIZE(42,40,1.5)", 4.0 / 3.0),
        ("=PERCENTRANK(A1:A6,3)", 0.4),
        ("=PERCENTRANK.INC(A1:A6,3.5)", 0.5),
        ("=PERCENTRANK.EXC(A1:A6,3,6)", 0.428571),
        ("=PERCENTILE.EXC(A1:A6,0.25)", 1.75),
        ("=QUARTILE.EXC(A1:A6,1)", 1.75),
        ("=RANK.AVG(2,C1:C6,1)", 2.5),
        ("=NORM.DIST(42,40,1.5,TRUE)", 0.9087887802741321),
        ("=NORMDIST(42,40,1.5,FALSE)", 0.10934004978399577),
        ("=NORM.S.DIST(-8,TRUE)", 6.220960574271784e-16),
        ("=NORM.S.DIST(0,FALSE)", 0.3989422804014327),
        ("=NORMSDIST(0)", 0.5),
        ("=NORM.S.INV(0.975)", 1.959963984540054),
        ("=NORMSINV(0.025)", -1.959963984540054),
        ("=NORM.INV(0.9087887802741321,40,1.5)", 42.0),
        ("=NORMINV(0.5,40,1.5)", 40.0),
        ("=T.DIST(1,1,TRUE)", 0.75),
        ("=T.DIST(1,1,FALSE)", 0.15915494309189535),
        ("=T.DIST.RT(-1,1)", 0.75),
        ("=T.DIST.2T(12,3)", 0.0012450158007893367),
        ("=T.INV(0.75,1)", 1.0),
        ("=T.INV.2T(0.5,1)", 1.0),
        ("=T.INV.2T(T.DIST.2T(12,3),3)", 12.0),
        ("=CONFIDENCE.NORM(0.05,2.5,50)", 0.692951912174839),
        ("=CONFIDENCE(0.05,2.5,50)", 0.692951912174839),
        ("=CONFIDENCE.T(0.05,1,2)", 8.98464353209376),
        ("=GAMMA(-0.5)", -3.544907701811032),
        ("=GAMMA(5)", 24.0),
        ("=GAMMALN(5)", 3.1780538303479458),
    ] {
        s.enter(pos("Z1"), formula);
        let Value::Num(actual) = calc(&s).value(pos("Z1")) else {
            panic!("{formula}");
        };
        assert!(
            (actual - expected).abs() <= expected.abs() * 1e-9,
            "{formula}: {actual}"
        );
    }
}

#[test]
fn fx3_equal_decimal_samples_have_exactly_zero_spread() {
    for name in ["VAR", "VARP", "STDEV", "STDEVP", "AVEDEV"] {
        for values in ["0.1,0.1,0.1", "1E300,1E300,1E300"] {
            assert_eq!(show(&format!("={name}({values})")), "0", "{name}: {values}");
        }
    }
    check(&[
        ("=VAR(1E15,1E15+1,1E15+2)", "1"),
        ("=ROUND(VARP(1E15,1E15+1,1E15+2),9)", "0.666666667"),
        ("=VAR(0.1)", "#DIV/0!"),
        ("=VARP(0.1)", "0"),
        ("=VAR(1,1/0)", "#DIV/0!"),
    ]);
}

#[test]
fn fx3_regression_and_covariance_ignore_large_common_offsets() {
    for (x0, y0) in [(0.0, 0.0), (1e15, 1e15), (1e15, -1e15)] {
        let mut s = Sheet::default();
        for (row, y) in [0.0, 2.0, 2.0, 4.0].into_iter().enumerate() {
            s.enter(Pos::new(0, row as u32), &(x0 + row as f64).to_string());
            s.enter(Pos::new(1, row as u32), &(y0 + y).to_string());
        }
        s.enter(pos("C1"), "=STEYX(B1:B4,A1:A4)");
        s.enter(pos("C2"), &format!("=FORECAST({},B1:B4,A1:A4)", x0 + 2.5));
        let c = calc(&s);
        let Value::Num(error) = c.value(pos("C1")) else {
            panic!("STEYX");
        };
        assert!(
            (error - 0.6324555320336759).abs() < 1e-12,
            "{x0}, {y0}: {error}"
        );
        assert_eq!(c.value(pos("C2")), Value::Num(y0 + 3.2));
    }
    let s = sheet(&[
        ("A1", "1000000000000000"),
        ("A2", "1000000000000001"),
        ("A3", "1000000000000001"),
        ("B1", "1000000000000000"),
        ("B2", "1000000000000000"),
        ("B3", "1000000000000001"),
        ("C1", "=COVARIANCE.P(A1:A3,B1:B3)"),
        ("C2", "=COVARIANCE.S(A1:A3,B1:B3)"),
    ]);
    let c = calc(&s);
    for (cell, expected) in [("C1", 1.0 / 9.0), ("C2", 1.0 / 6.0)] {
        let Value::Num(actual) = c.value(pos(cell)) else {
            panic!("{cell}");
        };
        assert!((actual - expected).abs() < 1e-12, "{cell}: {actual}");
    }
}

#[test]
fn fx3_student_t_is_continuous_at_large_degrees() {
    // The normal-limit expansion gives this tail to well beyond these digits.
    for degrees in [999999999, 1000000000, 1000000001] {
        let s = sheet(&[
            ("A1", &format!("=T.DIST.RT(1.73,{degrees})")),
            ("A2", &format!("=T.DIST(-1.73,{degrees},TRUE)")),
            ("A3", &format!("=T.INV(1-A1,{degrees})")),
        ]);
        let c = calc(&s);
        for cell in ["A1", "A2"] {
            let Value::Num(actual) = c.value(pos(cell)) else {
                panic!("{cell}");
            };
            assert!(
                (actual - 0.0418151377678661).abs() < 1e-12,
                "{degrees}: {actual}"
            );
        }
        let Value::Num(inverse) = c.value(pos("A3")) else {
            panic!("inverse");
        };
        assert!((inverse - 1.73).abs() < 1e-10, "{degrees}: {inverse}");
    }
}

#[test]
fn fx3_gamma_preserves_distance_from_negative_integer_poles() {
    // Reference values from the platform's independent gamma implementation.
    for (input, expected) in [
        ("-1E-12", -1000000000000.5773),
        ("-1+1E-12", -1000022122209.926),
        ("-1-1E-12", 999911107319.8473),
        ("-10+1E-12", 275548.6958009871),
    ] {
        let s = sheet(&[("A1", &format!("=GAMMA({input})"))]);
        let Value::Num(actual) = calc(&s).value(pos("A1")) else {
            panic!("{input}");
        };
        assert!((actual / expected - 1.0).abs() < 1e-12, "{input}: {actual}");
    }
    check(&[
        ("=GAMMA(-1)", "#NUM!"),
        ("=GAMMA(0)", "#NUM!"),
        ("=GAMMA(5)", "24"),
    ]);
}

#[test]
fn statistics_reject_invalid_arguments() {
    check(&[
        ("=COVARIANCE.P(B2:B4,C2:C5)", "#N/A"),
        ("=COVARIANCE.S(B2:B2,C2:C2)", "#DIV/0!"),
        ("=SKEW(1,1,1)", "#DIV/0!"),
        ("=KURT(1,2,3)", "#DIV/0!"),
        ("=TRIMMEAN(B2:B4,1)", "#NUM!"),
        ("=PERCENTILE.EXC(B2:B4,0)", "#NUM!"),
        ("=PERCENTRANK(B2:B4,2)", "#NUM!"),
        ("=PERCENTRANK(B2:B4,7,0)", "#NUM!"),
        ("=RANK.AVG(3,B2:B4,1,4)", "#VALUE!"),
        ("=STANDARDIZE(1,0,0)", "#NUM!"),
        ("=NORM.INV(0,0,1)", "#NUM!"),
        ("=T.DIST.2T(-1,3)", "#NUM!"),
        ("=T.DIST(1,0.5,TRUE)", "#NUM!"),
        ("=CONFIDENCE.T(0.05,1,1)", "#DIV/0!"),
        ("=GAMMA(0)", "#NUM!"),
        ("=GAMMALN(-1)", "#NUM!"),
    ]);
}

#[test]
fn statistics_review_arguments_and_tails() {
    check(&[
        ("=SKEW(0.1,0.1,0.1)", "#DIV/0!"),
        ("=KURT(0.1,0.1,0.1,0.1,0.1,0.1)", "#DIV/0!"),
        ("=PEARSON(B2:B4,C2:C4,1)", "#VALUE!"),
        ("=ROUND(SKEW(1E12,1E12,1E12+1),9)", "1.732050808"),
        ("=RSQ(D1:D3,D1:D3)", "#N/A"),
        ("=ROUND(NORM.S.INV(1E-200),10)", "-30.20559418"),
        ("=ROUND(T.DIST.RT(1,1E16),9)", "0.158655254"),
        ("=ROUND(T.INV(1E-200,1)/(-3.183098862E199),9)", "1"),
        ("=ROUND(T.INV(0.500001,1E16)/NORM.S.INV(0.500001),9)", "1"),
        ("=ROUND(GAMMA(-171.01)/7.655094595E-308,9)", "1"),
        ("=GAMMA(10)-FACT(9)", "0"),
    ]);
}

#[test]
fn statistics_review_ranges_and_rounding() {
    let mut s = sheet(&[
        ("C1", "=1/0"),
        ("C2", "2"),
        ("C3", "4"),
        ("D2", "3"),
        ("D3", "5"),
        ("E1", "0.1"),
        ("E2", "0.1"),
        ("E3", "0.1"),
        ("F1", "1"),
        ("F2", "2"),
        ("F3", "3"),
    ]);
    for r in 0..100 {
        s.enter(Pos::new(0, r), &((r + 1) * (r + 1)).to_string());
    }
    let wrong: Vec<_> = [
        ("=TRIMMEAN(A1:A100,58%)-SUM(A30:A71)/42", "0"),
        ("=PERCENTILE.EXC(A1:A48,1/49)", "1"),
        ("=PERCENTILE.EXC(A1:A48,48/49)", "2304"),
        ("=PERCENTILE.EXC(A1:A100,100/101)", "10000"),
        ("=PERCENTILE.EXC(A1:A48,1/49-1E-12)", "#NUM!"),
        ("=CORREL(C1:C3,D1:D3)", "#DIV/0!"),
        ("=CORREL(D1:D3,C1:C3)", "#DIV/0!"),
        ("=RSQ(E1:E3,E1:E3)", "#DIV/0!"),
        ("=STEYX(F1:F3,E1:E3)", "#DIV/0!"),
        ("=SLOPE(F1:F3,E1:E3)", "#DIV/0!"),
        ("=TRIMMEAN(A1:A4,0.4999999999)", "7.5"),
    ]
    .into_iter()
    .filter_map(|(f, want)| {
        s.enter(pos("Z1"), f);
        let got = shown(&s, "Z1");
        (got != want).then_some((f, want, got))
    })
    .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn conversion_review_regressions() {
    check(&[
        ("=CONVERT(1,\"day\",\"sec\")", "86400"),
        ("=CONVERT(1,\"yr\",\"day\")", "365.25"),
        ("=CONVERT(1,\"bushel\",\"m3\")=0.03523907016688", "TRUE"),
        ("=ROUND(CONVERT(144,\"Pica2\",\"pica2\"),9)", "1"),
        ("=ROUND(CONVERT(144,\"Pica^2\",\"pica^2\"),9)", "1"),
        ("=ROUND(CONVERT(1728,\"Pica3\",\"pica3\"),9)", "1"),
        ("=ROUND(CONVERT(1728,\"Pica^3\",\"pica^3\"),9)", "1"),
        ("=CONVERT(1,\"pICA2\",\"m2\")", "#N/A"),
        ("=BITLSHIFT(8,1.5)", "#NUM!"),
        ("=BITRSHIFT(8,1.5)", "#NUM!"),
        ("=BITLSHIFT(0,53.5)", "#NUM!"),
        ("=BITRSHIFT(0,-53.5)", "#NUM!"),
        ("=BITLSHIFT(0,53)", "0"),
        ("=BITRSHIFT(0,-53)", "0"),
        ("=HEX2DEC(1000000000000000)", "#NUM!"),
        ("=HEX2DEC(\"1E15\")", "7701"),
        ("=CONVERT(1,\"u\",\"kg\")=1.66053906892E-27", "TRUE"),
        (
            "=ABS(ATANH(-0.9999999999999999)+18.714973875118524)<1E-12",
            "TRUE",
        ),
        ("=ROUND(SQRTPI(1E308)/1.772453850905516E154,9)", "1"),
    ]);
}

#[test]
fn unit_conversions_follow_excel_groups_and_prefixes() {
    for (formula, expected) in [
        ("=CONVERT(1,\"lbm\",\"kg\")", 0.45359237),
        ("=CONVERT(1,\"mi\",\"m\")", 1609.344),
        ("=CONVERT(1,\"hr\",\"sec\")", 3600.0),
        ("=CONVERT(1,\"atm\",\"Pa\")", 101325.0),
        ("=CONVERT(1,\"lbf\",\"N\")", 4.4482216152605),
        ("=CONVERT(1,\"cal\",\"J\")", 4.1868),
        ("=CONVERT(1,\"HP\",\"W\")", 745.6998715822702),
        ("=CONVERT(1,\"ga\",\"T\")", 0.0001),
        ("=CONVERT(32,\"F\",\"C\")", 0.0),
        ("=CONVERT(1,\"mC\",\"C\")", 0.001),
        ("=CONVERT(491.67,\"Rank\",\"K\")", 273.15),
        ("=CONVERT(80,\"Reau\",\"C\")", 100.0),
        ("=CONVERT(1,\"uk_gal\",\"L\")", 4.54609),
        ("=CONVERT(1,\"ha\",\"m2\")", 10000.0),
        ("=CONVERT(1,\"kibyte\",\"byte\")", 1024.0),
        ("=CONVERT(1,\"Gibit\",\"byte\")", 134217728.0),
        ("=CONVERT(1,\"mph\",\"m/s\")", 0.44704),
        ("=CONVERT(1,\"cm\",\"mm\")", 10.0),
        ("=CONVERT(1,\"km2\",\"m^2\")", 1000000.0),
        ("=CONVERT(1,\"cm^3\",\"L\")", 0.001),
        ("=CONVERT(1,\"pica\",\"Picapt\")", 12.0),
        ("=CONVERT(1,\"stone\",\"lbm\")", 14.0),
    ] {
        let s = sheet(&[("Z1", formula)]);
        let Value::Num(actual) = calc(&s).value(pos("Z1")) else {
            panic!("{formula}");
        };
        assert!(
            (actual - expected).abs() <= expected.abs().max(1.0) * 1e-12,
            "{formula}"
        );
    }
}

#[test]
fn number_systems_bitwise_and_roman_follow_excel() {
    check(&[
        ("=ROUND(ASINH(SINH(1)),10)", "1"),
        ("=ROUND(ACOSH(COSH(2)),10)", "2"),
        ("=ROUND(ATANH(TANH(0.5)),10)", "0.5"),
        ("=ROUND(SQRTPI(25),6)", "8.862269"),
        ("=ACOSH(0)", "#NUM!"),
        ("=ATANH(1)", "#NUM!"),
        ("=SQRTPI(-1)", "#NUM!"),
        ("=ASINH(1,2)", "#VALUE!"),
        ("=BASE(7,2,4)", "0111"),
        ("=BASE(35,36)", "Z"),
        ("=DECIMAL(\"FF\",16)", "255"),
        ("=BIN2DEC(\"1111111111\")", "-1"),
        ("=BIN2HEX(\"1000000000\")", "FFFFFFFE00"),
        ("=BIN2OCT(\"1111111111\")", "7777777777"),
        ("=DEC2BIN(-512)", "1000000000"),
        ("=DEC2HEX(-1,1)", "FFFFFFFFFF"),
        ("=DEC2OCT(-1)", "7777777777"),
        ("=HEX2BIN(\"F\",8)", "00001111"),
        ("=HEX2DEC(\"FFFFFFFFFF\")", "-1"),
        ("=HEX2OCT(\"F\",4)", "0017"),
        ("=OCT2BIN(\"10\",6)", "001000"),
        ("=OCT2DEC(\"7777777777\")", "-1"),
        ("=OCT2HEX(\"10\",4)", "0008"),
        ("=BITAND(6,3)", "2"),
        ("=BITOR(6,3)", "7"),
        ("=BITXOR(6,3)", "5"),
        ("=BITLSHIFT(6,2)", "24"),
        ("=BITRSHIFT(24,2)", "6"),
        ("=BITLSHIFT(8,-1)", "4"),
        ("=BITRSHIFT(8,-1)", "16"),
        ("=ROMAN(499,0)", "CDXCIX"),
        ("=ROMAN(499,1)", "LDVLIV"),
        ("=ROMAN(499,2)", "XDIX"),
        ("=ROMAN(499,3)", "VDIV"),
        ("=ROMAN(499,4)", "ID"),
        ("=ROMAN(499,FALSE)", "ID"),
        ("=ROMAN(0)", ""),
        ("=ARABIC(ROMAN(3999))", "3999"),
        ("=ARABIC(\"-iv\")", "-4"),
        ("=CONVERT(1,\"m\",\"s\")", "#N/A"),
        ("=CONVERT(1,\"unknown\",\"m\")", "#N/A"),
        ("=CONVERT(\"cat\",\"m\",\"ft\")", "#VALUE!"),
        ("=CONVERT(1,\"kim\",\"m\")", "#N/A"),
        ("=BASE(9007199254740992,16)", "#NUM!"),
        ("=BASE(1,37)", "#NUM!"),
        ("=DECIMAL(\"2\",2)", "#NUM!"),
        ("=BIN2DEC(\"11111111111\")", "#NUM!"),
        ("=DEC2BIN(512)", "#NUM!"),
        ("=DEC2HEX(16,1)", "#NUM!"),
        ("=DEC2OCT(8,0)", "#NUM!"),
        ("=HEX2BIN(\"200\")", "#NUM!"),
        ("=BITAND(1.5,1)", "#NUM!"),
        ("=BITAND(281474976710656,1)", "#NUM!"),
        ("=BITLSHIFT(281474976710655,1)", "#NUM!"),
        ("=BITRSHIFT(1,54)", "#NUM!"),
        ("=ROMAN(4000)", "#VALUE!"),
        ("=ROMAN(1,5)", "#VALUE!"),
        ("=ARABIC(\"--I\")", "#VALUE!"),
        ("=ARABIC(REPT(\"M\",256))", "#VALUE!"),
    ]);
}

#[test]
fn typed_text_becomes_the_value_it_looks_like() {
    for (input, want) in [
        ("$1,200", "$1,200.00"),
        ("-$5.5", "-$5.50"),
        ("€1,200", "€1,200.00"),
        ("-£5.5", "-£5.50"),
        ("12.5 €", "12.50 €"),
        ("¥900", "¥900"),
        ("€", "€"),
        ("5€6", "5€6"),
        ("€5€", "€5€"),
        ("12.5%", "12.5%"),
        ("1,234.5", "1,234.5"),
        ("007", "7"),
        ("'007", "007"),
        ("1e3", "1000"),
        ("true", "TRUE"),
        ("2026-03-09", "Mar 9, 2026"),
        ("3/9/26", "Mar 9, 2026"),
        ("9 March 2026", "Mar 9, 2026"),
        ("2026-02-30", "2026-02-30"),
        ("1,2", "1,2"),
        ("inf", "inf"),
        ("555-1234", "555-1234"),
        ("12345678901", "12345678901"),
    ] {
        assert_eq!(
            shown(&sheet(&[("A1", input)]), "A1"),
            want,
            "typing {input:?}"
        );
    }
    let mut s = sheet(&[]);
    s.restyle(rect("A1"), |st| st.format = Format::Percent);
    s.enter(pos("A1"), "5");
    assert_eq!(
        shown(&s, "A1"),
        "5%",
        "a bare number in a percent cell is a percentage"
    );
    for (held, typed, want) in [
        ("$1", "€5", "€5.00"),
        ("€1", "$5", "$5.00"),
        ("€1", "5", "€5.00"),
        ("5 €", "€7", "7.00 €"),
    ] {
        s.enter(pos("C1"), "");
        s.restyle(rect("C1"), |st| *st = Style::default());
        s.enter(pos("C1"), held);
        s.enter(pos("C1"), typed);
        assert_eq!(shown(&s, "C1"), want, "{typed} over {held}");
    }
    s.restyle(rect("B1"), |st| st.format = Format::Text);
    s.enter(pos("B1"), "00501");
    assert_eq!(
        shown(&s, "B1"),
        "00501",
        "a text cell keeps a zip code's zeros"
    );
}

#[test]
fn results_take_the_format_of_what_they_total() {
    let s = sheet(&[
        ("A1", "$10"),
        ("A2", "$30"),
        ("A3", "=SUM(A1:A2)"),
        ("A4", "=A3*10%"),
        ("A5", "=A1/A2"),
        ("A6", "=COUNT(A1:A2)"),
        ("B1", "2026-12-25"),
        ("B2", "=B1+7"),
        ("B3", "=B2-B1"),
    ]);
    assert_eq!(shown(&s, "A3"), "$40.00");
    assert_eq!(shown(&s, "A4"), "$4.00", "through another formula");
    assert_eq!(
        shown(&s, "A5"),
        "0.3333333333",
        "dollars over dollars is a ratio"
    );
    assert_eq!(shown(&s, "A6"), "2");
    let s = sheet(&[
        ("A1", "€10"),
        ("A2", "€30"),
        ("A3", "=SUM(A1:A2)*2"),
        ("A4", "=A1/A2*A3"),
        ("A5", "60 €"),
        ("A6", "=A5/A2"),
    ]);
    assert_eq!(shown(&s, "A6"), "2");
    assert_eq!(shown(&s, "A3"), "€80.00");
    assert_eq!(shown(&s, "A4"), "€26.67");
    let s = sheet(&[("B1", "2026-12-25"), ("B2", "=B1+7"), ("B3", "=B2-B1")]);
    assert_eq!(shown(&s, "B2"), "Jan 1, 2027");
    assert_eq!(shown(&s, "B3"), "7");
}

#[test]
fn circular_formulas_say_so_and_others_still_compute() {
    let s = sheet(&[
        ("A1", "=B1"),
        ("B1", "=C1+1"),
        ("C1", "=A1"),
        ("D1", "=D1"),
        ("E1", "=F1+G1"),
        ("F1", "=G1"),
        ("G1", "2"),
    ]);
    for p in ["A1", "B1", "C1", "D1"] {
        assert_eq!(shown(&s, p), "#CIRC!", "{p}");
    }
    assert_eq!(shown(&s, "E1"), "4", "two paths to one cell is not a loop");
}

#[test]
fn used_bounds_follow_sparse_edits_and_snapshots() {
    let mut s = sheet(&[("A4", "1"), ("Z10", "end")]);
    s.restyle(rect("C60000"), |st| st.bold = true);
    let saved = s.clone();
    assert_eq!(s.used(), (26, 60_000));
    s.clear(rect("C60000"));
    assert_eq!(s.used(), (26, 60_000), "formatting still occupies the cell");
    s.put(pos("C60000"), Cell::default());
    assert_eq!(s.used(), (26, 10));
    s.splice(Splice {
        cols: false,
        at: 2,
        count: 3,
    });
    assert_eq!(s.used(), (26, 13));
    s.splice(Splice {
        cols: true,
        at: 25,
        count: -1,
    });
    assert_eq!(s.used(), (1, 7));
    s.clear(rect("A:A"));
    assert_eq!(s.used(), (0, 0));
    assert_eq!(saved.used(), (26, 60_000));
}

#[test]
fn a_very_long_chain_of_formulas_computes() {
    let mut s = Sheet::default();
    s.enter(Pos::new(0, 0), "1");
    // Entered so that evaluation meets the far end first.
    for r in 1..20_000 {
        s.enter(Pos::new(0, r), &format!("=A{r}+1"));
    }
    s.enter(Pos::new(1, 0), "=A20000");
    assert_eq!(calc(&s).value(Pos::new(1, 0)), Value::Num(20_000.0));
    let nested = format!("={}1{}", "(".repeat(5000), ")".repeat(5000));
    assert_eq!(
        show(&nested),
        "#ERROR!",
        "absurd nesting is refused, not a crash"
    );
}

#[test]
fn copied_formulas_shift_only_relative_references() {
    let shift = |f: &str| parse::shift_input(f, 1, 2);
    assert_eq!(shift("=A1+$A1+A$1+$A$1"), "=B3+$A3+B$1+$A$1");
    assert_eq!(shift("=SUM(A1:B2, C:C, 3:3)"), "=SUM(B3:C4, D:D, 5:5)");
    assert_eq!(shift("=\"A1\"&LOG10(A1)"), "=\"A1\"&LOG10(B3)");
    assert_eq!(parse::shift_input("=A1+B5", -1, 0), "=#REF!+A5");
}

#[test]
fn formulas_follow_inserted_and_deleted_rows() {
    let base = sheet(&[
        ("A1", "1"),
        ("A2", "2"),
        ("A3", "3"),
        ("A4", "4"),
        ("C1", "=SUM(A1:A4)"),
        ("C2", "=A3"),
        ("C3", "=SUM($A$2:A3)"),
        ("C4", "=SUM(A:A)"),
    ]);
    let edited = |at, count| {
        let mut s = base.clone();
        s.splice(Splice {
            cols: false,
            at,
            count,
        });
        s
    };
    let s = edited(1, 2);
    assert_eq!(s.input(pos("C1")), "=SUM(A1:A6)");
    assert_eq!(s.input(pos("C4")), "=A5");
    assert_eq!(shown(&s, "C1"), "10");

    let s = edited(2, -1);
    assert_eq!(s.input(pos("C1")), "=SUM(A1:A3)");
    assert_eq!(s.input(pos("C2")), "=#REF!");
    assert_eq!(s.input(pos("C3")), "=SUM(A:A)", "row 4 moved up");
    assert_eq!(shown(&s, "C1"), "7");

    let s = edited(1, -2);
    assert_eq!(s.input(pos("C1")), "=SUM(A1:A2)");
    let mut s = base.clone();
    s.splice(Splice {
        cols: false,
        at: 0,
        count: -2,
    });
    assert_eq!(
        s.input(pos("C1")),
        "=SUM($A$1:A1)",
        "a range losing its first rows starts at the cut"
    );

    let mut s = base;
    s.set_width(2, 200.0);
    s.splice(Splice {
        cols: true,
        at: 0,
        count: 1,
    });
    assert_eq!(s.input(pos("D1")), "=SUM(B1:B4)");
    assert_eq!(s.width(3), 200.0);
}

#[test]
fn header_alone_has_no_sortable_data() {
    let mut s = sheet(&[("A1", "Item")]);
    s.header = true;
    assert_eq!(s.sort_within(rect("A1:C1")), None);
}

#[test]
fn closing_totals_sort_only_exact_upward_aggregates() {
    for (formula, closes) in [
        ("=SUM(B2,B4)", true),
        ("=SUM(B2:B2)", true),
        ("=SUM(B1:B4)", true),
        ("=AVERAGE(B2:B4)", true),
        ("=MIN(B2:B4)", true),
        ("=MAX(B2:B4)", true),
        ("=COUNT(B2:B4)", true),
        ("=MAX(0,B3-5)", false),
        ("=SUM(B2:B4)+1", false),
        ("=SUM(B2,7)", false),
        ("=SUM(A2:A4)", false),
        ("=SUM(B2:B5)", false),
    ] {
        let mut s = sheet(&[
            ("A1", "Kind"),
            ("B1", "Amount"),
            ("A2", "Tea"),
            ("B2", "10"),
            ("A3", "Coffee"),
            ("B3", "20"),
            ("A4", "Tea"),
            ("B4", "30"),
            ("A5", "Grand Total"),
            ("B5", formula),
        ]);
        s.header = true;
        let end = if closes { 3 } else { 4 };
        let expected = Rect::new(pos("A2"), Pos::new(1, end));
        assert_eq!(s.sort_within(rect("A1:B5")), Some(expected), "{formula}");
        assert_eq!(s.sort_region(pos("B3")), Some(expected), "{formula}");
        if formula == "=SUM(B2:B4)+1" || formula == "=SUM(B2,B4)" {
            s.sort(expected, 1, true, calc(&s).values());
            assert_eq!(
                shown(&s, if closes { "B5" } else { "B2" }),
                if closes { "40" } else { "61" }
            );
        }
    }
    let s = sheet(&[("A1", "1"), ("A2", "=SUM(A1:A1)"), ("A3", "=SUM(A1:A2)")]);
    assert_eq!(s.sort_within(rect("A1:A3")), Some(rect("A1:A3")));
}

#[test]
fn sorting_moves_whole_rows_and_leaves_headers_and_totals() {
    let mut s = sheet(&[
        ("A1", "Item"),
        ("B1", "Cost"),
        ("C1", "With tax"),
        ("A2", "Tent"),
        ("B2", "300"),
        ("C2", "=B2*2"),
        ("A3", "Stove"),
        ("B3", "45"),
        ("C3", "=B3*2"),
        ("A4", "Lamp"),
        ("B4", "120"),
        ("C4", "=B4*2"),
        ("A5", "Total"),
        ("B5", "=SUM(B2:B4)"),
    ]);
    s.header = true;
    let region = s.sort_region(pos("B3")).unwrap();
    assert_eq!(region, rect("A2:C4"));
    s.sort(region, 1, false, calc(&s).values());
    let col = |c: &str| {
        (2..=5)
            .map(|r| shown(&s, &format!("{c}{r}")))
            .collect::<Vec<_>>()
    };
    assert_eq!(col("A"), ["Stove", "Lamp", "Tent", "Total"]);
    assert_eq!(col("B"), ["45", "120", "300", "465"]);
    assert_eq!(col("C")[..3], ["90", "240", "600"]);
}

#[test]
fn filling_continues_sequences() {
    let filled = |cells: &[(&str, &str)], src: &str, dst: &str| {
        let mut s = sheet(cells);
        s.fill(rect(src), rect(dst));
        rect(dst)
            .iter()
            .map(|p| calc(&s).display(&s, p))
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(filled(&[("A1", "5")], "A1", "A1:A3"), "5 5 5");
    assert_eq!(
        filled(&[("A1", "1"), ("A2", "3")], "A1:A2", "A1:A4"),
        "1 3 5 7"
    );
    assert_eq!(
        filled(&[("A3", "1"), ("A4", "3")], "A3:A4", "A1:A4"),
        "-3 -1 1 3",
        "upward"
    );
    assert_eq!(
        filled(&[("A1", "Week 9")], "A1", "A1:C1"),
        "Week 9 Week 10 Week 11"
    );
    assert_eq!(filled(&[("A1", "Nov")], "A1", "A1:C1"), "Nov Dec Jan");
    assert_eq!(
        filled(&[("A1", "2026-12-31")], "A1", "A1:A2"),
        "Dec 31, 2026 Jan 1, 2027"
    );
    assert_eq!(
        filled(&[("A1", "x"), ("A2", "no")], "A1:A2", "A1:A5"),
        "x no x no x"
    );
    assert_eq!(
        filled(&[("A1", "2"), ("A2", "3"), ("B1", "=A1*10")], "B1", "B1:B2"),
        "20 30"
    );
}

#[test]
fn filling_knows_calendars_quarters_letters_and_numbered_names() {
    let next = |from: &str| {
        let from: Vec<&str> = from.split(" | ").collect();
        let cells: Vec<String> = (1..=from.len()).map(|row| format!("A{row}")).collect();
        let cells = cells.iter().map(String::as_str).zip(from.iter().copied());
        let mut s = sheet(&cells.collect::<Vec<_>>());
        let (last, end) = (from.len(), from.len() + 4);
        s.fill(rect(&format!("A1:A{last}")), rect(&format!("A1:A{end}")));
        let new = rect(&format!("A{}:A{end}", last + 1));
        let shown: Vec<_> = new.iter().map(|p| calc(&s).display(&s, p)).collect();
        shown.join(" | ")
    };
    for (from, to) in [
        // Months and years are not equally long.
        (
            "1/1/2026 | 2/1/2026",
            "Mar 1, 2026 | Apr 1, 2026 | May 1, 2026 | Jun 1, 2026",
        ),
        (
            "1/31/2026 | 2/28/2026",
            "Mar 31, 2026 | Apr 30, 2026 | May 31, 2026 | Jun 30, 2026",
        ),
        (
            "1/30/2028 | 2/29/2028",
            "Mar 30, 2028 | Apr 30, 2028 | May 30, 2028 | Jun 30, 2028",
        ),
        (
            "2/29/2024 | 2/28/2025",
            "Feb 28, 2026 | Feb 28, 2027 | Feb 29, 2028 | Feb 28, 2029",
        ),
        (
            "1/1/2025 | 1/1/2026",
            "Jan 1, 2027 | Jan 1, 2028 | Jan 1, 2029 | Jan 1, 2030",
        ),
        (
            "10/15/2026 | 7/15/2026",
            "Apr 15, 2026 | Jan 15, 2026 | Oct 15, 2025 | Jul 15, 2025",
        ),
        (
            "1/5/2026 | 1/12/2026",
            "Jan 19, 2026 | Jan 26, 2026 | Feb 2, 2026 | Feb 9, 2026",
        ),
        (
            "1/1/2026 9:00 | 2/1/2026 9:00",
            "Mar 1, 2026 9:00 AM | Apr 1, 2026 9:00 AM | May 1, 2026 9:00 AM | Jun 1, 2026 9:00 AM",
        ),
        ("Nov | Dec | Jan", "Feb | Mar | Apr | May"),
        ("Fri | Mon", "Thu | Sun | Wed | Sat"),
        (
            "January 2026",
            "February 2026 | March 2026 | April 2026 | May 2026",
        ),
        (
            "Nov 2026 | Dec 2026",
            "Jan 2027 | Feb 2027 | Mar 2027 | Apr 2027",
        ),
        (
            "Feb 2027 | Dec 2026",
            "Oct 2026 | Aug 2026 | Jun 2026 | Apr 2026",
        ),
        ("2026-11", "2026-12 | 2027-01 | 2027-02 | 2027-03"),
        ("11/2026", "12/2026 | 01/2027 | 02/2027 | 03/2027"),
        ("Q3", "Q4 | Q1 | Q2 | Q3"),
        ("Q3 2026", "Q4 2026 | Q1 2027 | Q2 2027 | Q3 2027"),
        ("2026 Q4", "2027 Q1 | 2027 Q2 | 2027 Q3 | 2027 Q4"),
        ("Q9", "Q10 | Q11 | Q12 | Q13"),
        ("2025/26", "2026/27 | 2027/28 | 2028/29 | 2029/30"),
        (
            "FY 1998/99 | FY 1999/00",
            "FY 2000/01 | FY 2001/02 | FY 2002/03 | FY 2003/04",
        ),
        ("2025–2026", "2026–2027 | 2027–2028 | 2028–2029 | 2029–2030"),
        // As someone wrote them.
        ("friday", "saturday | sunday | monday | tuesday"),
        ("SEP", "OCT | NOV | DEC | JAN"),
        ("Tues", "Wed | Thu | Fri | Sat"),
        ("Aug | Sept", "Oct | Nov | Dec | Jan"),
        ("April | May", "June | July | August | September"),
        ("Apr | May", "Jun | Jul | Aug | Sep"),
        ("INV-0098", "INV-0099 | INV-0100 | INV-0101 | INV-0102"),
        ("Item 9", "Item 10 | Item 11 | Item 12 | Item 13"),
        ("001/2026", "002/2026 | 003/2026 | 004/2026 | 005/2026"),
        (
            "Budget 2026",
            "Budget 2027 | Budget 2028 | Budget 2029 | Budget 2030",
        ),
        ("5 km | 10 km", "15 km | 20 km | 25 km | 30 km"),
        (
            "1. Übung | 2. Übung",
            "3. Übung | 4. Übung | 5. Übung | 6. Übung",
        ),
        ("1st", "2nd | 3rd | 4th | 5th"),
        (
            "9th place | 10th place",
            "11th place | 12th place | 13th place | 14th place",
        ),
        ("20th | 21st", "22nd | 23rd | 24th | 25th"),
        ("A | B", "C | D | E | F"),
        ("Y | Z", "AA | AB | AC | AD"),
        ("c | b", "a | a | a | a"),
        ("a | c | e", "g | i | k | m"),
        // Nothing to go on from.
        ("A", "A | A | A | A"),
        ("Y | N", "Y | N | Y | N"),
        ("5 km", "5 km | 5 km | 5 km | 5 km"),
        ("1 | 2 | 4", "1 | 2 | 4 | 1"),
        (
            "10:30 Uhr | 11:00 Uhr",
            "10:30 Uhr | 11:00 Uhr | 10:30 Uhr | 11:00 Uhr",
        ),
        ("Jan 2026 | Feb", "Jan 2026 | Feb | Jan 2026 | Feb"),
        (
            "Order 12345678901234567890",
            "Order 12345678901234567890 | Order 12345678901234567890 | Order 12345678901234567890 | Order 12345678901234567890",
        ),
    ] {
        assert_eq!(next(from), to, "after {from}");
    }

    // A date that only shows its month or year goes on to the next one.
    for (pattern, to) in [
        ("mmm yyyy", ["Jan 2026", "Feb 2026", "Mar 2026"]),
        ("yyyy", ["2026", "2027", "2028"]),
        ("mmm d", ["Jan 31", "Feb 1", "Feb 2"]),
    ] {
        let mut s = sheet(&[("A1", "1/31/2026")]);
        s.restyle(rect("A1"), |style| {
            style.format = Format::Custom(pattern::Pattern::new(pattern));
        });
        s.fill(rect("A1"), rect("A1:A3"));
        assert_eq!(["A1", "A2", "A3"].map(|p| shown(&s, p)), to, "{pattern}");
    }

    // Far apart is no reason to stop.
    let mut s = sheet(&[("A1", "No. 1"), ("A2", "No. 999999999999999")]);
    s.fill(rect("A1:A2"), rect("A1:A20000"));
    assert_eq!(shown(&s, "A3"), "No. 1999999999999997");

    // In cells for text, digits are kept as they are.
    let mut s = Sheet::default();
    s.restyle(rect("A1:B2"), |style| style.format = Format::Text);
    for (p, input) in [("A1", "0098"), ("A2", "0099"), ("B1", "7"), ("B2", "7")] {
        s.enter(pos(p), input);
    }
    s.fill(rect("A1:B2"), rect("A1:B4"));
    assert_eq!(
        ["A3", "A4", "B3", "B4"].map(|p| shown(&s, p)),
        ["0100", "0101", "7", "7"]
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn csv_separator_honors_directives_and_quoted_punctuation() {
    let csv = |s: &str| delimited::file(s.as_bytes(), ',').unwrap();
    let rows = csv("Item;Cost\r\n\"Tea; hot\";1,50");
    assert_eq!(rows[1], ["Tea; hot", "1,50"]);
    assert_eq!(csv("\u{feff}sep=;\r\nOne;Two")[0], ["One", "Two"]);
    assert_eq!(csv("SEP=,\nOne;Two\nThree;Four")[1], ["Three;Four"]);
    assert_eq!(csv("\"One;Two\"\n\"Three;Four\"")[0], ["One;Two"]);
    assert_eq!(csv("One;Two\nThree")[0], ["One;Two"]);
    assert_eq!(csv("Item,Note\nTea,\"a;b\"")[1], ["Tea", "a;b"]);
    assert_eq!(delimited::file(b"sep=;\n1;2", '\t').unwrap()[0], ["sep=;"]);
}

#[test]
fn delimited_text_round_trips() {
    let rows = vec![
        vec!["a".to_string(), "b,\"c\"".into()],
        vec!["line\nbreak".into(), String::new()],
    ];
    assert_eq!(
        delimited::read(&delimited::write(rows.clone(), ','), ','),
        rows
    );
    assert_eq!(
        delimited::read("1\t2\r\n3\t4\r\n", '\t'),
        [["1", "2"], ["3", "4"]]
    );
    assert_eq!(delimited::read("5\" pipe\tx", '\t'), [["5\" pipe", "x"]]);
}

#[test]
fn column_names_round_trip() {
    for (i, name) in [
        (0, "A"),
        (25, "Z"),
        (26, "AA"),
        (51, "AZ"),
        (52, "BA"),
        (701, "ZZ"),
    ] {
        assert_eq!(col_name(i), name);
        assert_eq!(refs::col_index(name), Some(i));
    }
}

#[test]
fn looked_up_blank_cells_stay_blank_until_a_cell_shows_them() {
    // Ana 10, Ben 20, Cid 30 and nothing for Dee.
    let found = [
        "INDEX(A2:D5,4,4)",
        "XLOOKUP(\"Dee\",A2:A5,D2:D5)",
        "XLOOKUP(\"Dee\",A:A,D:D)",
        "XLOOKUP(\"Dee\",A2:A5&\"\",D2:D5)",
        "VLOOKUP(\"Dee\",A2:D5,4,FALSE)",
        "HLOOKUP(\"Q3\",A1:D5,5,FALSE)",
        "LOOKUP(\"Dee\",A2:A5,D2:D5)",
        "IF(TRUE,D5)",
        "IFS(TRUE,D5)",
        "IFERROR(D5,1)",
        "IFNA(D5,1)",
    ];
    let mut cases = vec![];
    for f in found {
        cases.push((format!("={f}"), "0"));
        cases.push((format!("={f}+1"), "1"));
        cases.push((format!("={f}&\"!\""), "!"));
        cases.push((format!("=IF({f}=\"\",\"none\",\"some\")"), "none"));
        cases.push((format!("=ISBLANK({f})"), "TRUE"));
    }
    // Whole rows and columns are the cells themselves. Text and blank ones don't count.
    for (f, shown) in [
        ("AVERAGE(INDEX(A2:D5,0,4))", "20"),
        ("AVERAGE(INDEX(A1:D5,0,4))", "20"),
        ("MIN(INDEX(A2:D5,0,MATCH(\"Q3\",A1:D1,0)))", "10"),
        ("COUNT(INDEX(A2:D5,,4))", "3"),
        ("COUNTBLANK(INDEX(A2:D5,0,4))", "1"),
        ("SUMIFS(INDEX(A2:D5,0,4),INDEX(A2:D5,0,2),\">1\")", "50"),
        ("SUM(INDEX(A2:D5,3,))", "36"),
        ("SUM(INDEX(A2:D5,3,0))", "36"),
        ("SUM(INDEX(A2:D5,0,0))", "70"),
        ("AVERAGE(XLOOKUP(\"Q3\",A1:D1,A2:D5))", "20"),
        ("COUNT(XLOOKUP(\"Ben\",A2:A5,A2:D5))", "2"),
        ("AVERAGE(INDEX(A2:D5,4,4),10)", "10"),
        ("COUNT(IF(TRUE,D5))", "0"),
        ("SUM(IF(TRUE,A2),1)", "1"),
        ("SUM(CHOOSE(1,A2),1)", "1"),
        ("INDEX(D:D,3)", "20"),
        ("INDEX(A2:D5,5,1)", "#REF!"),
        ("INDEX(A2:D5,1,5)", "#REF!"),
        ("INDEX(A2:D5,-1,1)", "#REF!"),
    ] {
        cases.push((format!("={f}"), shown));
    }
    let mut cells = vec![];
    for (r, row) in [
        "Name|Q1|Q2|Q3",
        "Ana|1||10",
        "Ben|2||20",
        "Cid|3|3|30",
        "Dee|1",
    ]
    .iter()
    .enumerate()
    {
        for (c, input) in row.split('|').enumerate() {
            cells.push((
                format!("{}{}", col_name(c as u32), r + 1),
                input.to_string(),
            ));
        }
    }
    let at = |i: usize| format!("F{}", i + 1);
    let formulas = cases
        .iter()
        .enumerate()
        .map(|(i, (f, _))| (at(i), f.clone()));
    cells.extend(formulas);
    let cells: Vec<_> = cells.iter().map(|(at, f)| (&**at, &**f)).collect();
    let s = sheet(&cells);
    let wrong: Vec<_> = cases
        .iter()
        .enumerate()
        .map(|(i, (f, want))| (f, *want, shown(&s, &at(i))))
        .filter(|(_, want, got)| want != got)
        .collect();
    assert!(wrong.is_empty(), "(formula, expected, got): {wrong:#?}");
}
