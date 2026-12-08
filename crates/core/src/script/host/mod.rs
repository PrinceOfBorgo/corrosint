//! Functions available to scripts, on top of Rhai's standard library.
//! Documented for script authors in `scripts/README.md`.

mod html;
mod http;
mod map;
mod map_server;
mod testing;

pub(super) use html::clear_cache as clear_html_cache;

use {
    super::{ScriptResult, item},
    crate::{
        env::Env,
        graph::{ParamValue, Params},
    },
    rhai::{Array, Dynamic, Engine, NativeCallContext, module_resolvers::FileModuleResolver},
    std::{
        path::Path,
        sync::{Arc, Mutex},
        time::Duration,
    },
};

/// State of the node being run, attached to the script call as its tag.
pub(super) struct RunState {
    params: Params,
    reports: Mutex<Vec<String>>,
}

impl RunState {
    pub(super) fn new(params: Params) -> Arc<Self> {
        Arc::new(Self {
            params,
            reports: Mutex::default(),
        })
    }

    pub(super) fn take_reports(&self) -> Vec<String> {
        std::mem::take(&mut self.reports.lock().unwrap())
    }

    fn of(ctx: &NativeCallContext) -> ScriptResult<Arc<Self>> {
        ctx.tag()
            .and_then(|tag| tag.clone().try_cast::<Arc<Self>>())
            .ok_or_else(|| {
                format!("`{}` is only available while a node runs", ctx.fn_name()).into()
            })
    }
}

/// An engine for the scripts in `dir` (`import` paths are relative to it).
pub(super) fn engine(dir: &Path) -> Engine {
    let mut engine = Engine::new();
    // Debug builds default to limits too low for nested declarations.
    engine.set_max_expr_depths(256, 256);
    engine.set_module_resolver(FileModuleResolver::new_with_path(dir));

    item::register(&mut engine);
    html::register(&mut engine);
    http::register(&mut engine);
    map::register(&mut engine);
    testing::register(&mut engine, dir);

    engine
        .register_fn("param", param)
        .register_fn(
            "report",
            |ctx: NativeCallContext, message: &str| -> ScriptResult<()> {
                RunState::of(&ctx)?
                    .reports
                    .lock()
                    .unwrap()
                    .push(message.to_owned());
                Ok(())
            },
        )
        .register_fn("env", |name: &str| -> Dynamic {
            std::env::var(name)
                .ok()
                .or_else(|| Env::from_file(".env").ok()?.get(name).cloned())
                .map_or(Dynamic::UNIT, Dynamic::from)
        })
        .register_fn("sleep", |ms: i64| {
            std::thread::sleep(Duration::from_millis(ms.max(0) as u64))
        })
        .register_fn("join", |items: Array, separator: &str| -> String {
            items
                .into_iter()
                .map(|item| {
                    if item.is_string() {
                        item.into_string().unwrap()
                    } else {
                        item.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(separator)
        })
        .register_fn("url_encode", |text: &str| {
            urlencoding::encode(text).into_owned()
        })
        .register_fn(
            "url_join",
            |base: &str, url: &str| -> ScriptResult<String> {
                reqwest::Url::parse(base)
                    .and_then(|base| base.join(url))
                    .map(String::from)
                    .map_err(|error| format!("cannot join `{base}` and `{url}`: {error}").into())
            },
        )
        .register_fn("open_url", |url: &str| -> ScriptResult<()> {
            webbrowser::open(url).map_err(|error| format!("cannot open `{url}`: {error}").into())
        });
    engine
}

fn param(ctx: NativeCallContext, name: &str) -> ScriptResult<Dynamic> {
    let state = RunState::of(&ctx)?;
    if !state.params.specs().iter().any(|spec| spec.name == name) {
        return Err(format!("undeclared parameter `{name}`").into());
    }
    Ok(match state.params.get(name) {
        Some(ParamValue::Text(text)) => text.into(),
        Some(ParamValue::Number(number)) => number.into(),
        Some(ParamValue::Integer(integer)) => integer.into(),
        Some(ParamValue::Bool(flag)) => flag.into(),
        None => Dynamic::UNIT,
    })
}
