//! File explorer, notes and trash.

pub mod file_mentions;
pub mod files;
pub mod journal;
pub mod other_apps;
pub mod recent_folders;
pub mod text_search;
pub mod trash;

#[cfg(test)]
mod file_mentions_tests;
#[cfg(test)]
mod files_tests;
#[cfg(test)]
mod journal_tests;
#[cfg(test)]
mod other_apps_tests;
#[cfg(test)]
mod recent_folders_tests;
#[cfg(test)]
mod trash_tests;
