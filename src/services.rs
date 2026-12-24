//! Google's advanced services: the ones Apps Script offers, and those a manifest turns on.

use std::fmt::Write;

use serde::{Deserialize, Serialize};

use crate::environment as env;
use crate::model::File;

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
    /// The name it gets unless the user chooses another one.
    pub symbol: &'static str,
    /// The one to suggest comes first.
    pub versions: &'static [&'static str],
}

const fn api(title: &'static str, id: &'static str, symbol: &'static str, versions: &'static [&'static str]) -> Api {
    Api { title, id, symbol, versions }
}

/// The services of <https://developers.google.com/apps-script/advanced>, with the ids of clasp
/// (`src/core/apis.ts`) and the versions of Google's API directory
/// (<https://www.googleapis.com/discovery/v1/apis>). Those Google has shut down are left out.
pub static APIS: [Api; 44] = [
    api("Admin SDK API: Directory", "admin", "AdminDirectory", &["directory_v1"]),
    api("Admin SDK API: Reports", "admin", "AdminReports", &["reports_v1"]),
    api("AdSense Management API", "adsense", "AdSense", &["v2"]),
    api("BigQuery API", "bigquery", "BigQuery", &["v2"]),
    api("Campaign Manager 360 API", "dfareporting", "DoubleClickCampaigns", &["v5"]),
    api("Cloud Identity Groups API", "cloudidentity", "CloudIdentityGroups", &["v1", "v1beta1"]),
    api("Display & Video 360 API", "displayvideo", "DisplayVideo", &["v4", "v5", "v3", "v2"]),
    api("DV360 Bid Manager API", "doubleclickbidmanager", "DoubleClickBidManager", &["v2"]),
    api("Enterprise License Manager API", "licensing", "AdminLicenseManager", &["v1"]),
    api("Gmail API", "gmail", "Gmail", &["v1"]),
    api("Google Analytics Admin API", "analyticsadmin", "AnalyticsAdmin", &["v1beta", "v1alpha"]),
    api("Google Analytics Data API", "analyticsdata", "AnalyticsData", &["v1beta"]),
    api("Google Calendar API", "calendar", "Calendar", &["v3"]),
    api("Google Chat API", "chat", "Chat", &["v1"]),
    api("Google Classroom API", "classroom", "Classroom", &["v1"]),
    api("Google Docs API", "docs", "Docs", &["v1"]),
    api("Google Drive Activity API", "driveactivity", "DriveActivity", &["v2"]),
    api("Google Drive API", "drive", "Drive", &["v3", "v2"]),
    api("Google Drive Labels API", "drivelabels", "DriveLabels", &["v2", "v2beta"]),
    api("Google People API", "peopleapi", "People", &["v1"]),
    api("Google Sheets API", "sheets", "Sheets", &["v4"]),
    api("Google Slides API", "slides", "Slides", &["v1"]),
    api("Google Tasks API", "tasks", "Tasks", &["v1"]),
    api("Google Workspace Events API", "workspaceevents", "WorkspaceEvents", &["v1"]),
    api("Google Workspace Reseller API", "reseller", "AdminReseller", &["v1"]),
    api("Groups Migration API", "groupsmigration", "AdminGroupsMigration", &["v1"]),
    api("Groups Settings API", "groupssettings", "AdminGroupsSettings", &["v1"]),
    api("Merchant API: Accounts", "merchantapi", "MerchantApiAccounts", &["accounts_v1"]),
    api("Merchant API: Conversions", "merchantapi", "MerchantApiConversions", &["conversions_v1"]),
    api("Merchant API: Data Sources", "merchantapi", "MerchantApiDataSources", &["datasources_v1"]),
    api("Merchant API: Inventories", "merchantapi", "MerchantApiInventories", &["inventories_v1"]),
    api("Merchant API: Issue Resolution", "merchantapi", "MerchantApiIssueResolution", &["issueresolution_v1"]),
    api("Merchant API: Local Feeds Partnership", "merchantapi", "MerchantApiLfp", &["lfp_v1"]),
    api("Merchant API: Notifications", "merchantapi", "MerchantApiNotifications", &["notifications_v1"]),
    api("Merchant API: Order Tracking", "merchantapi", "MerchantApiOrderTracking", &["ordertracking_v1"]),
    api("Merchant API: Products", "merchantapi", "MerchantApiProducts", &["products_v1"]),
    api("Merchant API: Promotions", "merchantapi", "MerchantApiPromotions", &["promotions_v1"]),
    api("Merchant API: Quota", "merchantapi", "MerchantApiQuota", &["quota_v1"]),
    api("Merchant API: Reports", "merchantapi", "MerchantApiReports", &["reports_v1"]),
    api("Tag Manager API", "tagmanager", "TagManager", &["v2", "v1"]),
    api("Vertex AI API", "aiplatform", "VertexAI", &["v1", "v1beta1"]),
    api("YouTube Analytics API", "youtubeAnalytics", "YouTubeAnalytics", &["v2"]),
    api("YouTube Content ID API", "youtubePartner", "YouTubeContentId", &["v1"]),
    api("YouTube Data API", "youtube", "YouTube", &["v3"]),
];

/// The API a service of a manifest is. Several have the same id, and are told apart by their version.
pub fn api_of(service: &Service) -> Option<&'static Api> {
    let mut same = APIS.iter().filter(|a| a.id == service.id);
    let exact = same.clone().find(|a| a.versions.contains(&&*service.version));
    // a version that isn't offered any more
    exact.or_else(|| same.next().filter(|_| same.next().is_none()))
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

/// Declares the services whose names the Apps Script types don't have: some have none, and the user
/// may have chosen another name.
pub fn declarations(services: &[Service], types: &[impl AsRef<File>]) -> String {
    let is_declared = |name: &str| {
        let declaration = format!("declare var {name}:");
        types.iter().any(|f| f.as_ref().tree.text.contains(&declaration))
    };
    let mut out = String::from("// The advanced services of appsscript.json that the Apps Script types don't name.\n");
    for service in services.iter().filter(|s| env::is_identifier(&s.symbol) && !is_declared(&s.symbol)) {
        // the types are those of the version that is suggested
        let api = api_of(service).filter(|a| a.versions[0] == service.version);
        let known = api.map(|a| if a.symbol == "YouTubeContentId" { "YoutubePartner" } else { a.symbol });
        let ty = match known.filter(|name| is_declared(name)) {
            Some(name) => format!("NonNullable<typeof {name}>"),
            None => "any".into(),
        };
        let _ = writeln!(out, "declare var {}: {ty}", service.symbol);
    }
    out
}
