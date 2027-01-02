//! The search box above a section's tabs (Words, Grammar), for all of them.

use dioxus::prelude::*;

use crate::app::Route;
use crate::icons::{Icon, IconName};

/// Results shown on a tab that has no match of its own; Coverage lists the
/// rest.
pub(crate) const ELSEWHERE_MAX: usize = 10;

/// How many items the search finds, for the tabs' labels.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct MatchCounts {
    pub(crate) staged: usize,
    /// Under review or graduated, as List shows them.
    pub(crate) list: usize,
    pub(crate) coverage: usize,
}

/// The box itself. In the tabs' layout, so that it stays as it is, caret and
/// all, from tab to tab.
#[component]
pub(crate) fn SearchBox(
    /// The section's search, kept over a trip to the lookup.
    search: Signal<String>,
    label: &'static str,
    placeholder: &'static str,
    /// Where typing goes, from a tab with nothing to search.
    leave_to: Option<Route>,
) -> Element {
    // The input's text when it was last made, and a count to make it anew.
    // Clearing does that rather than set a `value`: echoing one back breaks
    // Japanese IME composition on Android (see the lookup search box).
    let mut made = use_signal(|| (0u32, search.peek().clone()));
    rsx! {
        div { class: "toolbar section-search",
            for (generation, seed) in std::iter::once(made.read().clone()) {
                input {
                    key: "{generation}",
                    r#type: "search",
                    placeholder,
                    "aria-label": label,
                    initial_value: "{seed}",
                    oninput: {
                        let leave_to = leave_to.clone();
                        move |e| {
                            let text = e.value();
                            if let Some(to) = leave_to.clone().filter(|_| !text.trim().is_empty()) {
                                navigator().push(to);
                            }
                            search.set(text);
                        }
                    },
                }
            }
            if !search.read().is_empty() {
                button {
                    class: "icon-btn",
                    title: "Clear the search",
                    "aria-label": "Clear the search",
                    onclick: move |_| {
                        search.write().clear();
                        made.with_mut(|(generation, seed)| {
                            *generation += 1;
                            seed.clear();
                        });
                    },
                    Icon { name: IconName::X }
                }
            }
        }
    }
}
