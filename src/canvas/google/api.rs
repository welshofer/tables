//! OAuth exchanges and Drive and Sheets requests. Only `write` changes a spreadsheet. Keep
//! endpoints and field masks here so a picker callback or imported client file can't redirect
//! credentials.

use super::{Client, File, MIME, SCOPE, Spreadsheet, import::Import, oauth::Grant, send::UNSURE};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{collections::HashSet, sync::LazyLock, time::Duration};
use ureq::{
    Agent, Body,
    http::{HeaderValue, Response},
    tls::{RootCerts, TlsConfig, TlsProvider},
};

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Google returned incomplete information. Please try again.";
pub(super) const SIGN_IN: &str = "Google access expired or was denied. Please sign in again.";
pub(super) const REFUSED: &str = "Google didn’t accept these changes, so nothing was sent.";
const LIST_FIELDS: &str =
    "nextPageToken,incompleteSearch,files(id,name,mimeType,trashed,capabilities(canEdit))";
const PAGE_SIZE: usize = 100;
const MAX_PAGES: usize = 100;
const GRID_FIELDS: &str = concat!(
    "spreadsheetId,properties(title),sheets(",
    "properties(sheetId,title,sheetType,gridProperties(",
    "rowCount,columnCount,frozenRowCount,frozenColumnCount)),",
    "conditionalFormats(ranges,booleanRule),merges,",
    "data(startRow,startColumn,rowMetadata(hiddenByUser),columnMetadata(pixelSize,hiddenByUser),rowData(values(",
    "note,userEnteredValue,effectiveValue,formattedValue,pivotTable,dataValidation(condition,inputMessage,strict,showCustomUi),",
    "userEnteredFormat(numberFormat,textFormat(bold,italic,underline,strikethrough,fontSize,foregroundColorStyle,foregroundColor),",
    "horizontalAlignment,verticalAlignment,wrapStrategy,backgroundColorStyle,backgroundColor)))))"
);

static HTTP: LazyLock<Agent> = LazyLock::new(|| {
    Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(15)))
        // The Mac encrypts, and trusts what someone trusts in Keychain. An app without encryption
        // of its own has nothing to declare for export.
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent()
});

pub(super) struct Tokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
}

pub(super) struct User {
    pub id: String,
    pub email: String,
}

// Raw errors, response bodies and request URLs can contain private data.
#[derive(Clone, Copy, PartialEq)]
enum ResponseKind {
    Token,
    Metadata,
    List,
    Grid,
}

fn json(
    response: std::result::Result<Response<Body>, ureq::Error>,
    kind: ResponseKind,
) -> Result<Value> {
    let mut response =
        response.map_err(|_| "Couldn’t reach Google. Check your connection and try again.")?;
    match response.status().as_u16() {
        200 => (),
        400 if kind == ResponseKind::Token => return Err(SIGN_IN),
        400 if kind == ResponseKind::List => {
            return Err("Couldn’t list spreadsheets. Try refreshing.");
        }
        400 => return Err("Google couldn’t read this file. Check the selection and try again."),
        401 => return Err(SIGN_IN),
        403 => {
            return Err(
                "Access denied. Check file permissions and enable the Drive and Sheets APIs.",
            );
        }
        404 => return Err("This spreadsheet is unavailable. Please select it again."),
        429 => return Err("Google’s request limit was reached. Please try again later."),
        _ => return Err("Google couldn’t complete the request. Please try again later."),
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(if kind == ResponseKind::Grid {
            32 * 1024 * 1024
        } else {
            1_048_576
        })
        .read_to_vec()
        .map_err(|e| match e {
            ureq::Error::BodyExceedsLimit(_) if kind == ResponseKind::Grid => {
                "This spreadsheet is too large to import. Try a smaller file."
            }
            _ => INVALID,
        })?;
    serde_json::from_slice(&body).map_err(|_| INVALID)
}

fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.trim().is_empty())
}

fn parse_tokens(v: &Value) -> Result<Tokens> {
    if !text(&v["token_type"]).is_some_and(|t| t.eq_ignore_ascii_case("Bearer")) {
        return Err(INVALID);
    }
    if text(&v["scope"]) != Some(SCOPE) {
        return Err(SIGN_IN);
    }
    let access_token = text(&v["access_token"]).ok_or(INVALID)?.to_owned();
    let refresh_token = v
        .get("refresh_token")
        .map(|t| text(t).ok_or(INVALID).map(str::to_owned))
        .transpose()?;
    Ok(Tokens {
        access_token,
        refresh_token,
    })
}

fn tokens<'a>(client: &'a Client, mut form: Vec<(&str, &'a str)>) -> Result<Tokens> {
    form.push(("client_id", &client.client_id));
    if !client.client_secret.is_empty() {
        form.push(("client_secret", &client.client_secret));
    }
    parse_tokens(&json(
        HTTP.post("https://oauth2.googleapis.com/token")
            .send_form(form),
        ResponseKind::Token,
    )?)
}

pub(super) fn exchange(client: &Client, grant: &Grant) -> Result<Tokens> {
    tokens(
        client,
        vec![
            ("grant_type", "authorization_code"),
            ("code", &grant.code),
            ("redirect_uri", &grant.redirect_uri),
            ("code_verifier", &grant.verifier),
        ],
    )
}

pub(super) fn refresh(client: &Client, refresh_token: &str) -> Result<Tokens> {
    tokens(
        client,
        vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ],
    )
}

fn bearer(access_token: &str) -> Result<HeaderValue> {
    let mut auth = HeaderValue::try_from(format!("Bearer {access_token}")).map_err(|_| INVALID)?;
    auth.set_sensitive(true);
    Ok(auth)
}

/// Applies edits to a spreadsheet. Google makes all of them or none.
pub(super) fn write(access_token: &str, file_id: &str, body: &Value) -> Result<()> {
    if !valid_file_id(file_id) {
        return Err(INVALID);
    }
    let url = format!("https://sheets.googleapis.com/v4/spreadsheets/{file_id}:batchUpdate");
    let response = HTTP
        .post(url)
        .config()
        // Google gives up on a request after three minutes.
        .timeout_global(Some(Duration::from_secs(200)))
        .build()
        .query("fields", "spreadsheetId")
        .header("Authorization", bearer(access_token)?)
        .header("Content-Type", "application/json")
        .send(body.to_string());
    written(response.map(|response| response.status().as_u16()).ok())
}

// Without an answer, or with one from a server in trouble, the edits may still have been made.
fn written(status: Option<u16>) -> Result<()> {
    match status {
        Some(200) => Ok(()),
        Some(400) => Err(REFUSED),
        Some(401) => Err(SIGN_IN),
        Some(403) => Err("This Google account can’t edit the spreadsheet, so nothing was sent."),
        Some(404) => Err("This spreadsheet is unavailable, so nothing was sent."),
        Some(429) => {
            Err("Google’s request limit was reached, so nothing was sent. Try again later.")
        }
        _ => Err(UNSURE),
    }
}

fn get(access_token: &str, url: &str, fields: &str) -> Result<Value> {
    let auth = bearer(access_token)?;
    let response = HTTP
        .get(url)
        .query("fields", fields)
        .header("Authorization", auth)
        .call();
    json(
        response,
        match fields {
            GRID_FIELDS => ResponseKind::Grid,
            LIST_FIELDS => ResponseKind::List,
            _ => ResponseKind::Metadata,
        },
    )
}

pub(super) fn user(access_token: &str) -> Result<User> {
    let about = get(
        access_token,
        "https://www.googleapis.com/drive/v3/about",
        "user(permissionId,emailAddress,displayName)",
    )?;
    parse_user(&about["user"])
}

fn parse_user(user: &Value) -> Result<User> {
    Ok(User {
        id: text(&user["permissionId"]).ok_or(INVALID)?.to_owned(),
        email: text(&user["emailAddress"])
            .or_else(|| text(&user["displayName"]))
            .ok_or(INVALID)?
            .to_owned(),
    })
}

pub(super) fn valid_file_id(file_id: &str) -> bool {
    !file_id.is_empty()
        && file_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

// The drive.file grant limits this list to files already authorized for Tables.
// Read names and capabilities only. Opening a file checks its version separately.
pub(super) fn list_spreadsheets(token: &str, cancel: &AtomicBool) -> Result<Vec<File>> {
    list_pages(cancel, |url| get(token, url, LIST_FIELDS))
}

fn list_pages(
    cancel: &AtomicBool,
    mut fetch: impl FnMut(&str) -> Result<Value>,
) -> Result<Vec<File>> {
    let mut files = Vec::new();
    let mut seen_files = HashSet::new();
    let mut seen_tokens = HashSet::new();
    let mut page_token: Option<String> = None;
    for _ in 0..MAX_PAGES {
        if cancel.load(Ordering::Acquire) {
            return Err("Cancelled.");
        }
        let mut query = form_urlencoded::Serializer::new(String::new());
        query
            .append_pair("q", &format!("mimeType = '{MIME}' and trashed = false"))
            .append_pair("spaces", "drive")
            .append_pair("corpora", "user")
            .append_pair("includeItemsFromAllDrives", "true")
            .append_pair("supportsAllDrives", "true")
            .append_pair("orderBy", "modifiedTime desc,name")
            .append_pair("pageSize", &PAGE_SIZE.to_string());
        if let Some(token) = &page_token {
            query.append_pair("pageToken", token);
        }
        let page = fetch(&format!(
            "https://www.googleapis.com/drive/v3/files?{}",
            query.finish()
        ))?;
        if cancel.load(Ordering::Acquire) {
            return Err("Cancelled.");
        }
        if page["incompleteSearch"] == true {
            return Err("Google couldn’t search every drive. Try refreshing.");
        }
        let items = page["files"]
            .as_array()
            .filter(|items| items.len() <= PAGE_SIZE)
            .ok_or(INVALID)?;
        for item in items {
            if item["mimeType"] != MIME || item["trashed"] != false {
                continue;
            }
            let id = text(&item["id"])
                .filter(|id| valid_file_id(id))
                .ok_or(INVALID)?;
            let name = text(&item["name"]).ok_or(INVALID)?;
            if seen_files.insert(id.to_owned()) {
                files.push(File {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    editable: item["capabilities"]["canEdit"] == true,
                });
            }
        }
        // Drive can return empty intermediate pages and repeat a file that
        // was edited while paging. Only an absent token marks the end.
        let Some(next) = page.get("nextPageToken") else {
            return Ok(files);
        };
        let next = text(next).ok_or(INVALID)?;
        if !seen_tokens.insert(next.to_owned()) {
            return Err(INVALID);
        }
        page_token = Some(next.to_owned());
    }
    Err("Too many spreadsheets to list. Use Google Picker to choose a file.")
}

fn status(access_token: &str, file_id: &str) -> Result<(u64, bool)> {
    if !valid_file_id(file_id) {
        return Err("Invalid spreadsheet selection. Please choose one Google spreadsheet.");
    }
    let file = get(
        access_token,
        &format!("https://www.googleapis.com/drive/v3/files/{file_id}?supportsAllDrives=true"),
        "id,mimeType,trashed,version,capabilities(canEdit)",
    )?;
    file_info(&file, file_id)
}

/// Only the version, which is cheap to ask for.
pub(super) fn version(access_token: &str, file_id: &str) -> Result<u64> {
    status(access_token, file_id).map(|(version, _)| version)
}

pub(super) fn spreadsheet(access_token: &str, file_id: &str) -> Result<Spreadsheet> {
    let (version, editable) = status(access_token, file_id)?;
    let book = get(
        access_token,
        &format!("https://sheets.googleapis.com/v4/spreadsheets/{file_id}"),
        "spreadsheetId,properties(title),sheets(properties(sheetId,title))",
    )?;
    parse_book(&book, file_id, version, editable)
}

// Read the tabs together and bracket the read with Drive version checks. A
// concurrent edit must never attach a newer version to an older snapshot.
pub(super) fn download(access_token: &str, file_id: &str, account_id: String) -> Result<Import> {
    let (version, _) = status(access_token, file_id)?;
    let book = get(
        access_token,
        &format!("https://sheets.googleapis.com/v4/spreadsheets/{file_id}"),
        GRID_FIELDS,
    )?;
    let (after, editable) = status(access_token, file_id)?;
    if version != after {
        return Err("The spreadsheet changed while it was being read. Please try again.");
    }
    let file = parse_book(&book, file_id, version, editable)?;
    Import::read(file, account_id, book["sheets"].as_array().ok_or(INVALID)?)
}

fn file_info(file: &Value, id: &str) -> Result<(u64, bool)> {
    if file["id"] != id || file["mimeType"] != MIME || file["trashed"] != false {
        return Err("Choose a Google spreadsheet that isn’t in the trash.");
    }
    let version = text(&file["version"])
        .and_then(|v| v.parse().ok())
        .ok_or(INVALID)?;
    Ok((version, file["capabilities"]["canEdit"] == true))
}

fn parse_book(book: &Value, id: &str, version: u64, editable: bool) -> Result<Spreadsheet> {
    let sheets = book["sheets"].as_array().ok_or(INVALID)?;
    if book["spreadsheetId"] != id || sheets.is_empty() {
        return Err(INVALID);
    }
    let mut tabs = Vec::new();
    let mut sheet_ids = Vec::new();
    let mut seen = HashSet::new();
    for sheet in sheets {
        let props = &sheet["properties"];
        let sheet_id = props
            .get("sheetId")
            .unwrap_or(&Value::from(0))
            .as_u64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or(INVALID)?;
        if !seen.insert(sheet_id) {
            return Err(INVALID);
        }
        sheet_ids.push(sheet_id);
        tabs.push(text(&props["title"]).ok_or(INVALID)?.to_owned());
    }
    Ok(Spreadsheet {
        id: id.to_owned(),
        name: text(&book["properties"]["title"])
            .ok_or(INVALID)?
            .to_owned(),
        tabs,
        sheet_ids,
        version,
        editable,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn drive_list_follows_opaque_tokens_and_keeps_most_recent_first() {
        let sheet = |id, name, edit| json!({"id":id,"name":name,"mimeType":MIME,"trashed":false,"capabilities":{"canEdit":edit}});
        let mut pages = [
            (None, json!({
                "files": [sheet("z_1", "Prévisions", true), {"mimeType":"text/plain","trashed":false}],
                "nextPageToken":"a&b?=+/%"
            })),
            (Some("a&b?=+/%"), json!({"files": [],"nextPageToken":"token2"})),
            (Some("token2"), json!({"files": [
                sheet("z_1", "duplicate", true),
                {"mimeType":MIME,"trashed":true},
                sheet("a-2", "Annual report", false)
            ]})),
        ].into_iter();
        let files = list_pages(&AtomicBool::new(false), |url| {
            let (endpoint, query) = url.split_once('?').unwrap();
            assert_eq!(endpoint, "https://www.googleapis.com/drive/v3/files");
            let params: std::collections::HashMap<_, _> =
                form_urlencoded::parse(query.as_bytes()).collect();
            assert_eq!(
                params["q"],
                format!("mimeType = '{MIME}' and trashed = false")
            );
            assert_eq!(params["corpora"], "user");
            assert_eq!(params["includeItemsFromAllDrives"], "true");
            assert_eq!(params["supportsAllDrives"], "true");
            assert_eq!(params["orderBy"], "modifiedTime desc,name");
            let (token, response) = pages.next().unwrap();
            assert_eq!(params.get("pageToken").map(|v| v.as_ref()), token);
            Ok(response)
        })
        .unwrap();
        assert!(pages.next().is_none());
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "Prévisions");
        assert_eq!(files[0].id, "z_1");
        assert!(files[0].editable);
        assert_eq!(files[1].id, "a-2");
        assert!(!files[1].editable);
    }

    #[test]
    fn drive_list_rejects_bad_metadata_and_incomplete_or_repeated_pages() {
        let cancel = AtomicBool::new(false);
        for response in [
            json!({}),
            json!({"files":[],"nextPageToken":""}),
            json!({"files":[],"nextPageToken":"repeated"}),
            json!({"files":[],"incompleteSearch":true}),
            json!({"files":[{"id":"bad/path","name":"ok","mimeType":MIME,"trashed":false}]}),
            json!({"files":[{"id":"good","name":"  ","mimeType":MIME,"trashed":false}]}),
        ] {
            assert!(list_pages(&cancel, |_| Ok(response.clone())).is_err());
        }
        let mut n = 0;
        assert!(
            list_pages(&cancel, |_| {
                n += 1;
                Ok(json!({"files":[],"nextPageToken":n.to_string()}))
            })
            .is_err()
        );
        assert_eq!(n, MAX_PAGES);
    }

    #[test]
    fn drive_list_can_be_empty_or_cancelled_and_propagates_expiry() {
        let cancel = AtomicBool::new(false);
        let empty = list_pages(&cancel, |_| Ok(json!({"files":[]}))).unwrap();
        assert!(empty.is_empty());
        assert_eq!(list_pages(&cancel, |_| Err(SIGN_IN)).err(), Some(SIGN_IN));
        let result = list_pages(&cancel, |_| {
            cancel.store(true, Ordering::Release);
            Ok(json!({"files":[]}))
        });
        assert_eq!(result.err(), Some("Cancelled."));
        assert!(list_pages(&cancel, |_| panic!("cancelled")).is_err());
    }

    #[test]
    fn only_a_scoped_bearer_can_be_used_and_refresh_can_omit_a_new_refresh_token() {
        let mut v = json!({"token_type":"Bearer","access_token":"a","scope": SCOPE});
        assert!(parse_tokens(&v).unwrap().refresh_token.is_none());
        v["refresh_token"] = "b".into();
        assert_eq!(
            parse_tokens(&v).unwrap().refresh_token.as_deref(),
            Some("b")
        );
        for (field, value) in [
            ("scope", "drive"),
            ("token_type", "Other"),
            ("access_token", ""),
            ("refresh_token", ""),
        ] {
            let mut invalid = v.clone();
            invalid[field] = value.into();
            assert!(parse_tokens(&invalid).is_err());
        }
    }

    #[test]
    fn errors_do_not_expose_response_contents_and_redirects_are_rejected() {
        let read = |status: u16, body: &str| {
            json(
                Ok(Response::builder()
                    .status(status)
                    .body(Body::builder().data(body))
                    .unwrap()),
                ResponseKind::Metadata,
            )
        };
        assert_eq!(read(401, "private token"), Err(SIGN_IN));
        assert!(read(302, "{}").is_err());
        assert_eq!(read(200, "{"), Err(INVALID));
        assert_eq!(
            read(200, &format!("{}{{}}", " ".repeat(1_048_576))),
            Err(INVALID)
        );
    }

    #[test]
    fn only_a_clear_refusal_says_nothing_was_sent() {
        assert_eq!(written(Some(200)), Ok(()));
        for status in [None, Some(302), Some(500), Some(503)] {
            assert_eq!(written(status), Err(UNSURE), "{status:?}");
        }
        for status in [400, 403, 404, 429] {
            let refused = written(Some(status)).unwrap_err();
            assert!(refused.contains("nothing was sent"));
        }
    }

    #[test]
    fn display_name_can_substitute_for_email_but_never_for_account_id() {
        let mut user = json!({"displayName": "Ada"});
        assert!(parse_user(&user).is_err());
        user["permissionId"] = "42".into();
        assert_eq!(parse_user(&user).unwrap().email, "Ada");
        user["emailAddress"] = "a@example.com".into();
        assert_eq!(parse_user(&user).unwrap().email, "a@example.com");
    }

    #[test]
    fn require_matching_native_spreadsheet_and_unique_nonnegative_tabs() {
        let mut f = json!({"id":"abc","mimeType":MIME,"trashed":false,"version":"7","capabilities":{"canEdit":false}});
        assert_eq!(file_info(&f, "abc"), Ok((7, false)));
        assert!(file_info(&f, "other").is_err());
        f["trashed"] = true.into();
        assert!(file_info(&f, "abc").is_err());
        let mut book = json!({"spreadsheetId":"abc", "properties":{"title":"Sales"}, "sheets":[
            {"properties":{"sheetId":0, "title":"First"}}, {"properties":{"sheetId":7, "title":"Second"}}
        ]});
        let s = parse_book(&book, "abc", 7, true).unwrap();
        assert_eq!(s.sheet_ids, [0, 7]);
        assert_eq!(s.tabs, ["First", "Second"]);
        assert!(parse_book(&book, "other", 7, true).is_err());
        for bad in [0, -1, i64::MAX] {
            book["sheets"][1]["properties"]["sheetId"] = bad.into();
            assert!(parse_book(&book, "abc", 7, false).is_err());
        }
    }
}
