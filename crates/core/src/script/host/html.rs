//! `parse_html` and the methods of the documents and elements it returns.

use {
    crate::script::ScriptResult,
    ego_tree::NodeId,
    rhai::{Array, Dynamic, Engine},
    scraper::{ElementRef, Html, Selector},
    std::{cell::RefCell, sync::Arc},
};

/// A parsed page or one of its elements. Parsed HTML cannot be shared
/// between threads, so nodes keep the source and point into a per-thread
/// cache of the last parsed document (re-parsing gives the same node ids).
#[derive(Clone)]
struct HtmlNode {
    source: Arc<str>,
    /// `None` for the document itself.
    element: Option<NodeId>,
}

thread_local! {
    static DOCUMENT: RefCell<Option<(Arc<str>, Html)>> = const { RefCell::new(None) };
}

/// Frees the cached document of the current thread.
pub(in crate::script) fn clear_cache() {
    DOCUMENT.with_borrow_mut(|cache| *cache = None);
}

impl HtmlNode {
    fn parse(source: &str) -> Self {
        Self {
            source: source.into(),
            element: None,
        }
    }

    fn with<R>(&self, f: impl FnOnce(ElementRef) -> R) -> R {
        DOCUMENT.with_borrow_mut(|cache| {
            if !matches!(cache, Some((source, _)) if Arc::ptr_eq(source, &self.source)) {
                *cache = Some((Arc::clone(&self.source), Html::parse_document(&self.source)));
            }
            let (_, html) = cache.as_ref().unwrap();
            let element = match self.element {
                Some(id) => html
                    .tree
                    .get(id)
                    .and_then(ElementRef::wrap)
                    .expect("element of this document"),
                None => html.root_element(),
            };
            f(element)
        })
    }

    fn select(&self, css: &str) -> ScriptResult<Array> {
        let selector = selector(css)?;
        Ok(self.with(|element| {
            element
                .select(&selector)
                .map(|found| {
                    Dynamic::from(HtmlNode {
                        source: Arc::clone(&self.source),
                        element: Some(found.id()),
                    })
                })
                .collect()
        }))
    }

    /// Applies `f` to the first element matching `css`.
    fn first<R>(&self, css: &str, f: impl FnOnce(ElementRef) -> R) -> ScriptResult<Option<R>> {
        let selector = selector(css)?;
        Ok(self.with(|element| element.select(&selector).next().map(f)))
    }
}

fn selector(css: &str) -> ScriptResult<Selector> {
    Selector::parse(css).map_err(|error| format!("invalid CSS selector `{css}`: {error}").into())
}

/// Text content with whitespace collapsed.
fn text(element: ElementRef) -> String {
    element
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

fn attr(element: ElementRef, name: &str) -> Dynamic {
    element
        .value()
        .attr(name)
        .map_or(Dynamic::UNIT, |value| value.to_owned().into())
}

pub(super) fn register(engine: &mut Engine) {
    engine
        .register_type_with_name::<HtmlNode>("Html")
        .register_fn("parse_html", HtmlNode::parse)
        .register_fn("select", |node: &mut HtmlNode, css: &str| node.select(css))
        .register_fn(
            "select_first",
            |node: &mut HtmlNode, css: &str| -> ScriptResult<Dynamic> {
                let found = node.first(css, |found| found.id())?;
                Ok(found.map_or(Dynamic::UNIT, |id| {
                    Dynamic::from(HtmlNode {
                        source: Arc::clone(&node.source),
                        element: Some(id),
                    })
                }))
            },
        )
        .register_fn("text", |node: &mut HtmlNode| node.with(text))
        .register_fn(
            "text",
            |node: &mut HtmlNode, css: &str| -> ScriptResult<String> {
                Ok(node.first(css, text)?.unwrap_or_default())
            },
        )
        .register_fn(
            "texts",
            |node: &mut HtmlNode, css: &str| -> ScriptResult<Array> {
                let selector = selector(css)?;
                Ok(node.with(|element| {
                    element
                        .select(&selector)
                        .map(text)
                        .filter(|text| !text.is_empty())
                        .map(Dynamic::from)
                        .collect()
                }))
            },
        )
        .register_fn("attr", |node: &mut HtmlNode, name: &str| {
            node.with(|element| attr(element, name))
        })
        .register_fn(
            "attr",
            |node: &mut HtmlNode, css: &str, name: &str| -> ScriptResult<Dynamic> {
                Ok(node
                    .first(css, |found| attr(found, name))?
                    .unwrap_or(Dynamic::UNIT))
            },
        )
        .register_fn("html", |node: &mut HtmlNode| {
            node.with(|element| element.html())
        })
        .register_fn("inner_html", |node: &mut HtmlNode| {
            node.with(|element| element.inner_html())
        })
        .register_fn("to_string", |node: &mut HtmlNode| {
            node.with(|element| element.html())
        });
}
