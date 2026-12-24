//! Google's advanced services: the ones Apps Script offers, and those a manifest turns on.

use std::collections::BTreeMap;
use std::fmt::Write;

use openidea_plugin::{Diagnostic, Severity};
use serde::{Deserialize, Serialize};

use crate::environment as env;
use crate::ast::{Id, Kind};
use crate::imports;
use crate::model::{File, World};

pub const MISSING: &str = "missing-advanced-service";

/// An advanced service in `appsscript.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Service {
    /// The name scripts call it.
    pub symbol: String,
    pub id: String,
    pub version: String,
}

/// A service that can be turned on.
pub struct Api {
    pub title: &'static str,
    pub id: &'static str,
    /// The name it gets unless the user chooses another one, whatever its version.
    pub symbol: &'static str,
    /// The version it gets unless the user chooses another one.
    pub default: &'static str,
    pub versions: &'static [&'static str],
}

const fn api(
    title: &'static str,
    id: &'static str,
    symbol: &'static str,
    default: &'static str,
    versions: &'static [&'static str],
) -> Api {
    Api { title, id, symbol, default, versions }
}

const MERCHANT: [&str; 19] = [
    "accounts_v1",
    "accounts_v1alpha",
    "conversions_v1",
    "datasources_v1",
    "inventories_v1",
    "issueresolution_v1",
    "lfp_v1",
    "loyaltycustomers_v1",
    "loyaltycustomers_v1alpha",
    "notifications_v1",
    "ordertracking_v1",
    "products_v1",
    "productstudio_v1",
    "productstudio_v1alpha",
    "promotions_v1",
    "quota_v1",
    "reports_v1",
    "ucp_v1alpha",
    "reviews_v1",
];

/// What "Add a service" of the Apps Script editor offers, with the versions and names it suggests
/// (seen on 2026-12-24). The editor doesn't show the ids: they are those of clasp
/// (`src/core/apis.ts`), or else of Google's API directory.
pub static APIS: [Api; 33] = [
    api("AdSense Management API", "adsense", "AdSense", "v2", &["v2"]),
    api("Admin SDK API", "admin", "AdminDirectory", "directory_v1", &["directory_v1", "reports_v1"]),
    api("Agent Platform API", "aiplatform", "AgentPlatform", "v1", &["v1"]),
    api("BigQuery API", "bigquery", "BigQuery", "v2", &["v2"]),
    api("Campaign Manager 360 API", "dfareporting", "DoubleClickCampaigns", "v5", &["v5"]),
    api("Cloud Identity Groups API", "cloudidentity", "CloudIdentityGroups", "v1", &["v1"]),
    api("Content API for Shopping", "content", "ShoppingContent", "v2.1", &["v2.1"]),
    api("Display & Video 360 API", "displayvideo", "DisplayVideo", "v4", &["v4"]),
    api("DoubleClick Bid Manager API", "doubleclickbidmanager", "DoubleClickBidManager", "v2", &["v2"]),
    api("Drive API", "drive", "Drive", "v3", &["v2", "v3"]),
    api("Drive Activity API", "driveactivity", "DriveActivity", "v2", &["v2"]),
    api("Drive Labels API", "drivelabels", "DriveLabels", "v2beta", &["v2", "v2beta"]),
    api("Enterprise License Manager API", "licensing", "AdminLicenseManager", "v1", &["v1"]),
    api("Gmail API", "gmail", "Gmail", "v1", &["v1"]),
    api("Google Analytics Admin API", "analyticsadmin", "AnalyticsAdmin", "v1beta", &["v1alpha", "v1beta"]),
    api("Google Analytics Data API", "analyticsdata", "AnalyticsData", "v1beta", &["v1alpha", "v1beta"]),
    api("Google Calendar API", "calendar", "Calendar", "v3", &["v3"]),
    api("Google Chat API", "chat", "Chat", "v1", &["v1"]),
    api("Google Classroom API", "classroom", "Classroom", "v1", &["v1"]),
    api("Google Docs API", "docs", "Docs", "v1", &["v1"]),
    api("Google Sheets API", "sheets", "Sheets", "v4", &["v4"]),
    api("Google Slides API", "slides", "Slides", "v1", &["v1"]),
    api("Google Tasks API", "tasks", "Tasks", "v1", &["v1"]),
    api("Google Workspace Events API", "workspaceevents", "WorkspaceEvents", "v1", &["v1"]),
    api("Google Workspace Reseller API", "reseller", "AdminReseller", "v1", &["v1"]),
    api("Groups Migration API", "groupsmigration", "AdminGroupsMigration", "v1", &["v1"]),
    api("Groups Settings API", "groupssettings", "AdminGroupsSettings", "v1", &["v1"]),
    api("Merchant API", "merchantapi", "MerchantApi", "reviews_v1", &MERCHANT),
    api("People API", "peopleapi", "People", "v1", &["v1"]),
    api("Tag Manager API", "tagmanager", "TagManager", "v2", &["v2"]),
    api("YouTube Analytics API", "youtubeAnalytics", "YouTubeAnalytics", "v2", &["v1", "v2"]),
    api("YouTube Content ID API", "youtubePartner", "YouTubeContentId", "v1", &["v1"]),
    api("YouTube Data API v3", "youtube", "YouTube", "v3", &["v3"]),
];

/// Names Google's documentation uses, although the editor suggests others.
const DOCUMENTED: [(&str, &str, &str); 7] = [
    ("AdminReports", "admin", "reports_v1"),
    ("MerchantApiAccounts", "merchantapi", "accounts_v1"),
    ("MerchantApiDataSources", "merchantapi", "datasources_v1"),
    ("MerchantApiInventories", "merchantapi", "inventories_v1"),
    ("MerchantApiProducts", "merchantapi", "products_v1"),
    ("MerchantApiReports", "merchantapi", "reports_v1"),
    ("VertexAI", "aiplatform", "v1"),
];

/// The service code means by a name.
fn named(name: &str) -> Option<Service> {
    let suggested = APIS.iter().find(|a| a.symbol == name).map(|a| (a.id, a.default));
    let documented = || DOCUMENTED.iter().find(|(symbol, ..)| *symbol == name).map(|(_, id, version)| (*id, *version));
    let (id, version) = suggested.or_else(documented)?;
    Some(Service { symbol: name.to_owned(), id: id.to_owned(), version: version.to_owned() })
}

/// A service that is used, but isn't in the manifest.
pub struct Missing {
    pub node: Id,
    pub service: Service,
}

/// The uses, such as `Drive.Files`, of services other than the `enabled` ones.
pub fn missing(world: World<'_>, enabled: &[Service]) -> Vec<Missing> {
    let t = &world.file.tree;
    let is_other = |name: &str, node: Id| {
        !world.file.free.contains(name)
            || world.file.local(node).is_some()
            || world.is_project_global(name)
            || world.foreign_libraries().any(|l| l.name == name || l.symbols.contains_key(name))
            || imports::is_defined_globally(world.file, name)
    };
    let find = |node: Id| {
        let name = t.ident(node)?;
        let Kind::Dot { object, .. } = t.kind(t.parent(node)?) else { return None };
        let service = named(name).filter(|_| *object == node && enabled.iter().all(|s| s.symbol != name))?;
        (!is_other(name, node)).then_some(Missing { node, service })
    };
    t.ids().filter_map(find).collect()
}

pub fn diagnostics(world: World<'_>, enabled: &[Service]) -> Vec<Diagnostic> {
    let report = |m: Missing| {
        let title = api_of(&m.service).map_or("", |a| a.title);
        let message = format!("Advanced service '{}' ({title}) is not enabled in appsscript.json", m.service.symbol);
        Diagnostic::new(world.file.node_range(m.node), Severity::Error, message).code(MISSING)
    };
    missing(world, enabled).into_iter().map(report).collect()
}

/// The API a service of a manifest is.
pub fn api_of(service: &Service) -> Option<&'static Api> {
    APIS.iter().find(|a| a.id == service.id)
}

/// Why services can't have these names, next to libraries with the `others`.
pub fn problem(services: &[Service], others: &[String]) -> Option<String> {
    services.iter().enumerate().find_map(|(at, service)| {
        let name = &service.symbol;
        let is_taken = others.contains(name) || services[..at].iter().any(|s| s.symbol == *name);
        if !env::is_identifier(name) {
            Some(format!("'{name}' is not a JavaScript name. Use one such as Drive."))
        } else if is_taken {
            Some(format!("The name '{name}' is used twice in appsscript.json."))
        } else {
            None
        }
    })
}

/// The type the Apps Script types give a name, such as `GoogleAppsScript.Drive`.
fn declared<'a>(name: &str, types: &'a [impl AsRef<File>]) -> Option<&'a str> {
    let declaration = format!("declare var {name}:");
    types.iter().find_map(|f| {
        let (_, rest) = f.as_ref().tree.text.split_once(&declaration)?;
        Some(rest.split_once(';')?.0.trim().trim_end_matches("| undefined").trim_end())
    })
}

/// The type of a service. The Apps Script types have one version of each, the default one.
fn type_of<'a>(service: &Service, types: &'a [impl AsRef<File>]) -> &'a str {
    let name = match (&*service.id, &*service.version) {
        ("admin", "reports_v1") => Some("AdminReports"),
        ("youtubePartner", "v1") => Some("YoutubePartner"),
        ("drive", "v2") => Some("Drive_v2"),
        _ => api_of(service).filter(|a| a.default == service.version).map(|a| a.symbol),
    };
    name.and_then(|name| declared(name, types)).unwrap_or("any")
}

/// Declares the services whose names the Apps Script types don't have: some have none, and the user
/// may have chosen another name.
pub fn declarations(services: &[Service], types: &[impl AsRef<File>]) -> String {
    let mut out = String::from("// The advanced services of appsscript.json that the Apps Script types don't name.\n");
    for service in services.iter().filter(|s| env::is_identifier(&s.symbol) && declared(&s.symbol, types).is_none()) {
        let _ = writeln!(out, "declare var {}: {};", service.symbol, type_of(service, types));
    }
    out
}

/// The types of the services whose names the Apps Script types give to something else, such as
/// another version.
pub fn retyped(services: &[Service], types: &[impl AsRef<File>]) -> BTreeMap<String, String> {
    let is_complete = |s: &&Service| !s.id.is_empty() && !s.version.is_empty();
    let other = |s: &Service| {
        let ty = type_of(s, types);
        declared(&s.symbol, types).filter(|declared| *declared != ty).map(|_| (s.symbol.clone(), ty.to_owned()))
    };
    services.iter().filter(is_complete).filter_map(other).collect()
}
