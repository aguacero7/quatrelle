// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 Didier Gaudin
//! The folders People and Tasks keep their items in: address books in `books`, task lists (and
//! a task deleted) in `task_lists`.

use super::*;

mod books;
mod task_lists;

#[cfg(test)]
pub use books::BookAsk;
pub use books::BookForm;
pub(crate) use books::{draw_book_change, draw_book_properties};
#[cfg(test)]
pub use task_lists::TaskListAsk;
pub use task_lists::TaskListForm;
pub(crate) use task_lists::{draw_delete_task, draw_task_list_change};
