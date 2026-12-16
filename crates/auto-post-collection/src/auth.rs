//! Inherited auth: resolution along collection → folders → item and
//! application onto a resolved request. Contract: S6.

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;

use crate::error::TemplateError;
use crate::model::{ApiKeyLocation, Auth, Collection, Folder, RequestItem};
use crate::variables::{percent_encode, resolve_string, VariableStore};

/// Nearest auth definition: `auth` on the item wins over inner folders, which
/// win over outer folders, which win over the collection. `None` when no level
/// defines auth; `Some(Auth::NoAuth)` disables inherited auth.
pub fn effective_auth<'a>(
    collection: &'a Collection,
    folders: &[&'a Folder],
    item: &'a RequestItem,
) -> Option<&'a Auth> {
    item.auth
        .as_ref()
        .or_else(|| folders.iter().rev().find_map(|folder| folder.auth.as_ref()))
        .or(collection.auth.as_ref())
}

/// Applies `auth` to the resolved `headers` and `url`:
/// bearer/basic inject `Authorization`, apikey injects a header or appends an
/// encoded query parameter. An explicit header with the same name wins.
pub fn apply_auth(
    auth: &Auth,
    vars: &VariableStore,
    headers: &mut Vec<(String, String)>,
    url: &mut String,
) -> Result<(), TemplateError> {
    match auth {
        Auth::NoAuth => {}
        Auth::Bearer { token } => {
            let token = resolve_string(token, vars)?;
            add_header_unless_present(
                headers,
                "Authorization".to_owned(),
                format!("Bearer {token}"),
            );
        }
        Auth::Basic { username, password } => {
            let username = resolve_string(username, vars)?;
            let password = resolve_string(password, vars)?;
            let credentials = STANDARD.encode(format!("{username}:{password}"));
            add_header_unless_present(
                headers,
                "Authorization".to_owned(),
                format!("Basic {credentials}"),
            );
        }
        Auth::ApiKey {
            key,
            value,
            location,
        } => {
            let key = resolve_string(key, vars)?;
            let value = resolve_string(value, vars)?;
            match location {
                ApiKeyLocation::Header => {
                    if !key.is_empty() {
                        add_header_unless_present(headers, key, value);
                    }
                }
                ApiKeyLocation::Query => append_query_parameter(url, &key, &value),
            }
        }
    }
    Ok(())
}

fn add_header_unless_present(headers: &mut Vec<(String, String)>, name: String, value: String) {
    if !headers
        .iter()
        .any(|(existing, _)| existing.eq_ignore_ascii_case(&name))
    {
        headers.push((name, value));
    }
}

fn append_query_parameter(url: &mut String, key: &str, value: &str) {
    let fragment = url.find('#').map(|index| url.split_off(index));
    url.push(if url.contains('?') { '&' } else { '?' });
    url.push_str(&percent_encode(key));
    url.push('=');
    url.push_str(&percent_encode(value));
    if let Some(fragment) = fragment {
        url.push_str(&fragment);
    }
}
