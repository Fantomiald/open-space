use super::*;

fn counted(output: &str) -> Option<(f64, f64)> {
    test_count(output).map(|count| (count.passed.0, count.failed.0))
}

#[test]
fn counts_the_tests_of_the_usual_runners() {
    let cases = [
        ("# tests 48\n# suites 4\n# pass 47\n# fail 1\n# cancelled 0", 47.0, 1.0),
        ("ℹ tests 3\nℹ pass 3\nℹ fail 0", 3.0, 0.0),
        ("Test Suites: 1 failed, 3 passed, 4 total\nTests:       2 failed, 46 passed, 48 total", 46.0, 2.0),
        (" Test Files  3 passed (3)\n\u{1b}[2m      Tests \u{1b}[22m \u{1b}[1m\u{1b}[32m12 passed\u{1b}[39m\u{1b}[22m (12)", 12.0, 0.0),
        ("  Tests:    1 failed, 9 passed (22 assertions)\n  Duration: 0.4s", 9.0, 1.0),
        ("OK (12 tests, 30 assertions)", 12.0, 0.0),
        ("Tests: 12, Assertions: 30, Failures: 1, Errors: 1.", 10.0, 2.0),
        ("==== 1 failed, 20 passed in 1.32s ====", 20.0, 1.0),
        ("test result: ok. 5 passed; 0 failed; 0 ignored\n\ntest result: ok. 7 passed; 0 failed; 0 ignored", 12.0, 0.0),
        ("  14 passing (32ms)\n  1 failing", 14.0, 1.0),
        ("  6 passed (3.4s)", 6.0, 0.0),
    ];
    for (output, passed, failed) in cases {
        assert_eq!(counted(output), Some((passed, failed)), "{output}");
    }
}

#[test]
fn says_nothing_of_an_output_without_a_summary() {
    for output in ["", "200 text/csv", "the login passed\nTests are next", "# pass 0\n# fail 0"] {
        assert_eq!(counted(output), None, "{output}");
    }
}
