//! What the tests of this folder share.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::ready;

use super::Adb;
use crate::simulators::Ran;

/// Writes a file, and the folders it is in.
pub fn write(file: impl AsRef<Path>, text: &str) {
    let file = file.as_ref();
    std::fs::create_dir_all(file.parent().expect("a file in a folder")).expect("a folder");
    std::fs::write(file, text).expect("a file");
}

pub fn said(stdout: &str) -> Ran {
    Ran { code: 0, stdout: stdout.to_owned(), stderr: String::new() }
}

/// An `adb` that answers as the test says, and keeps what it was asked.
pub fn device(answer: impl Fn(&str) -> Ran + 'static) -> (Adb, Rc<RefCell<Vec<String>>>) {
    let asked: Rc<RefCell<Vec<String>>> = Rc::default();
    let kept = asked.clone();
    let adb: Adb = Rc::new(move |args: Vec<String>, _| {
        let line = args.join(" ");
        kept.borrow_mut().push(line.clone());
        ready(answer(&line)).boxed_local()
    });
    (adb, asked)
}
