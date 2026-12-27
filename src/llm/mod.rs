//! LLM providers and models stored in `<data>/pi-agent/models.json`.
//!
//! The file is mounted into `/root/.pi/agent` of the `pi` and `pi-web` containers, and saving it
//! keeps `defaultProvider`/`defaultModel` in the sibling `settings.json` valid. The form model
//! keeps the original JSON objects so unknown provider/model keys (compat, cost, headers, ...)
//! survive edits. Fetching models uses `baseUrl + /models`: first from inside the `proxy`
//! container (where compose names like `proxy` resolve), then from the host (where `proxy`
//! maps to `127.0.0.1`).

mod form;
mod page;
mod transport;

pub use form::*;
pub use page::*;
pub use transport::*;
