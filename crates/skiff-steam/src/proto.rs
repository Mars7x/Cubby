//! The Steam messages Skiff sends and reads, written out from Valve's
//! published definitions (SteamTracking/Protobufs: `steammessages_base`,
//! `_clientserver_login`, `_auth.steamclient`, `_player.steamclient`,
//! `_storebrowse.steamclient`). Only the fields Skiff uses are here; a
//! protobuf reader skips the rest, so the field numbers are what matter.

#![allow(missing_docs)]

use prost::Message;

/// What message a packet holds: its `EMsg` (`enums_clientserver.proto`).
pub(crate) mod emsg {
    pub(crate) const MULTI: u32 = 1;
    pub(crate) const SERVICE_METHOD: u32 = 146;
    pub(crate) const SERVICE_METHOD_CALL_FROM_CLIENT: u32 = 151;
    pub(crate) const CLIENT_HEART_BEAT: u32 = 703;
    pub(crate) const CLIENT_LOG_OFF: u32 = 706;
    pub(crate) const CLIENT_REMOVE_FRIEND: u32 = 714;
    pub(crate) const CLIENT_CHANGE_STATUS: u32 = 716;
    pub(crate) const CLIENT_PERSONA_STATE: u32 = 766;
    pub(crate) const CLIENT_FRIENDS_LIST: u32 = 767;
    pub(crate) const CLIENT_PLAYER_NICKNAME_LIST: u32 = 5587;
    pub(crate) const AM_CLIENT_SET_PLAYER_NICKNAME: u32 = 5588;
    pub(crate) const CLIENT_ADD_FRIEND: u32 = 791;
    pub(crate) const CLIENT_REQUEST_FRIEND_DATA: u32 = 815;
    /// Old messages, with no protobuf form (SteamKit's `emsg.steamd`).
    pub(crate) const CLIENT_SET_IGNORE_FRIEND: u32 = 855;
    pub(crate) const CLIENT_SET_IGNORE_FRIEND_RESPONSE: u32 = 856;
    pub(crate) const CLIENT_GET_USER_STATS: u32 = 818;
    pub(crate) const CLIENT_LOG_ON_RESPONSE: u32 = 751;
    pub(crate) const CLIENT_ACCOUNT_INFO: u32 = 768;
    pub(crate) const CLIENT_LICENSE_LIST: u32 = 780;
    pub(crate) const CLIENT_GET_DEPOT_DECRYPTION_KEY: u32 = 5438;
    pub(crate) const CLIENT_CHECK_APP_BETA_PASSWORD: u32 = 5450;
    pub(crate) const CLIENT_LOGON: u32 = 5514;
    pub(crate) const CLIENT_PICS_PRODUCT_INFO_REQUEST: u32 = 8903;
    pub(crate) const CLIENT_PICS_ACCESS_TOKEN_REQUEST: u32 = 8905;
    pub(crate) const CLIENT_PICS_PRIVATE_BETA_REQUEST: u32 = 8907;
    pub(crate) const SERVICE_METHOD_CALL_FROM_CLIENT_NON_AUTHED: u32 = 9804;
    pub(crate) const CLIENT_HELLO: u32 = 9805;
}

/// The protobuf header every message carries.
#[derive(Clone, PartialEq, Message)]
pub(crate) struct Header {
    #[prost(fixed64, optional, tag = "1")]
    pub steamid: Option<u64>,
    #[prost(int32, optional, tag = "2")]
    pub client_sessionid: Option<i32>,
    #[prost(fixed64, optional, tag = "10")]
    pub jobid_source: Option<u64>,
    #[prost(fixed64, optional, tag = "11")]
    pub jobid_target: Option<u64>,
    #[prost(string, optional, tag = "12")]
    pub target_job_name: Option<String>,
    #[prost(int32, optional, tag = "13")]
    pub eresult: Option<i32>,
    #[prost(string, optional, tag = "14")]
    pub error_message: Option<String>,
    #[prost(uint32, optional, tag = "32")]
    pub realm: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Multi {
    #[prost(uint32, optional, tag = "1")]
    pub size_unzipped: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "2")]
    pub message_body: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Hello {
    #[prost(uint32, optional, tag = "1")]
    pub protocol_version: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct HeartBeat {
    #[prost(bool, optional, tag = "1")]
    pub send_reply: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct IpAddress {
    #[prost(fixed32, optional, tag = "1")]
    pub v4: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Logon {
    #[prost(uint32, optional, tag = "1")]
    pub protocol_version: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    pub cell_id: Option<u32>,
    #[prost(uint32, optional, tag = "5")]
    pub client_package_version: Option<u32>,
    #[prost(string, optional, tag = "6")]
    pub client_language: Option<String>,
    #[prost(uint32, optional, tag = "7")]
    pub client_os_type: Option<u32>,
    #[prost(bool, optional, tag = "8")]
    pub should_remember_password: Option<bool>,
    #[prost(message, optional, tag = "11")]
    pub obfuscated_private_ip: Option<IpAddress>,
    #[prost(uint32, optional, tag = "33")]
    pub chat_mode: Option<u32>,
    #[prost(string, optional, tag = "50")]
    pub account_name: Option<String>,
    #[prost(string, optional, tag = "96")]
    pub machine_name: Option<String>,
    #[prost(bool, optional, tag = "102")]
    pub supports_rate_limit_response: Option<bool>,
    #[prost(string, optional, tag = "108")]
    pub access_token: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct LogonResponse {
    #[prost(int32, optional, tag = "1")]
    pub eresult: Option<i32>,
    #[prost(int32, optional, tag = "3")]
    pub heartbeat_seconds: Option<i32>,
    #[prost(uint32, optional, tag = "7")]
    pub cell_id: Option<u32>,
    #[prost(string, optional, tag = "16")]
    pub user_country: Option<String>,
    #[prost(fixed64, optional, tag = "20")]
    pub client_supplied_steamid: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct AccountInfo {
    #[prost(string, optional, tag = "1")]
    pub persona_name: Option<String>,
}

// Authentication (`steammessages_auth.steamclient.proto`).

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetPasswordRsaPublicKeyRequest {
    #[prost(string, optional, tag = "1")]
    pub account_name: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetPasswordRsaPublicKeyResponse {
    #[prost(string, optional, tag = "1")]
    pub publickey_mod: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub publickey_exp: Option<String>,
    #[prost(uint64, optional, tag = "3")]
    pub timestamp: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct DeviceDetails {
    #[prost(string, optional, tag = "1")]
    pub device_friendly_name: Option<String>,
    #[prost(int32, optional, tag = "2")]
    pub platform_type: Option<i32>,
    #[prost(int32, optional, tag = "3")]
    pub os_type: Option<i32>,
    #[prost(uint32, optional, tag = "4")]
    pub gaming_device_type: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct BeginViaQrRequest {
    #[prost(string, optional, tag = "1")]
    pub device_friendly_name: Option<String>,
    #[prost(int32, optional, tag = "2")]
    pub platform_type: Option<i32>,
    #[prost(message, optional, tag = "3")]
    pub device_details: Option<DeviceDetails>,
    #[prost(string, optional, tag = "4")]
    pub website_id: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct AllowedConfirmation {
    #[prost(int32, optional, tag = "1")]
    pub confirmation_type: Option<i32>,
    #[prost(string, optional, tag = "2")]
    pub associated_message: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct BeginViaQrResponse {
    #[prost(uint64, optional, tag = "1")]
    pub client_id: Option<u64>,
    #[prost(string, optional, tag = "2")]
    pub challenge_url: Option<String>,
    #[prost(bytes = "vec", optional, tag = "3")]
    pub request_id: Option<Vec<u8>>,
    #[prost(float, optional, tag = "4")]
    pub interval: Option<f32>,
    #[prost(message, repeated, tag = "5")]
    pub allowed_confirmations: Vec<AllowedConfirmation>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct BeginViaCredentialsRequest {
    #[prost(string, optional, tag = "1")]
    pub device_friendly_name: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub account_name: Option<String>,
    #[prost(string, optional, tag = "3")]
    pub encrypted_password: Option<String>,
    #[prost(uint64, optional, tag = "4")]
    pub encryption_timestamp: Option<u64>,
    #[prost(bool, optional, tag = "5")]
    pub remember_login: Option<bool>,
    #[prost(int32, optional, tag = "6")]
    pub platform_type: Option<i32>,
    #[prost(int32, optional, tag = "7")]
    pub persistence: Option<i32>,
    #[prost(string, optional, tag = "8")]
    pub website_id: Option<String>,
    #[prost(message, optional, tag = "9")]
    pub device_details: Option<DeviceDetails>,
    #[prost(string, optional, tag = "10")]
    pub guard_data: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct BeginViaCredentialsResponse {
    #[prost(uint64, optional, tag = "1")]
    pub client_id: Option<u64>,
    #[prost(bytes = "vec", optional, tag = "2")]
    pub request_id: Option<Vec<u8>>,
    #[prost(float, optional, tag = "3")]
    pub interval: Option<f32>,
    #[prost(message, repeated, tag = "4")]
    pub allowed_confirmations: Vec<AllowedConfirmation>,
    #[prost(uint64, optional, tag = "5")]
    pub steamid: Option<u64>,
    #[prost(string, optional, tag = "8")]
    pub extended_error_message: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PollStatusRequest {
    #[prost(uint64, optional, tag = "1")]
    pub client_id: Option<u64>,
    #[prost(bytes = "vec", optional, tag = "2")]
    pub request_id: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PollStatusResponse {
    #[prost(uint64, optional, tag = "1")]
    pub new_client_id: Option<u64>,
    #[prost(string, optional, tag = "2")]
    pub new_challenge_url: Option<String>,
    #[prost(string, optional, tag = "3")]
    pub refresh_token: Option<String>,
    #[prost(string, optional, tag = "4")]
    pub access_token: Option<String>,
    #[prost(bool, optional, tag = "5")]
    pub had_remote_interaction: Option<bool>,
    #[prost(string, optional, tag = "6")]
    pub account_name: Option<String>,
    #[prost(string, optional, tag = "7")]
    pub new_guard_data: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct UpdateWithGuardCodeRequest {
    #[prost(uint64, optional, tag = "1")]
    pub client_id: Option<u64>,
    #[prost(fixed64, optional, tag = "2")]
    pub steamid: Option<u64>,
    #[prost(string, optional, tag = "3")]
    pub code: Option<String>,
    #[prost(int32, optional, tag = "4")]
    pub code_type: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct Empty {}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GenerateAccessTokenRequest {
    #[prost(string, optional, tag = "1")]
    pub refresh_token: Option<String>,
    #[prost(fixed64, optional, tag = "2")]
    pub steamid: Option<u64>,
    #[prost(int32, optional, tag = "3")]
    pub renewal_type: Option<i32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GenerateAccessTokenResponse {
    #[prost(string, optional, tag = "1")]
    pub access_token: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub refresh_token: Option<String>,
}

// The account's games (`steammessages_player.steamclient.proto`).

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetOwnedGamesRequest {
    #[prost(uint64, optional, tag = "1")]
    pub steamid: Option<u64>,
    #[prost(bool, optional, tag = "2")]
    pub include_appinfo: Option<bool>,
    #[prost(bool, optional, tag = "3")]
    pub include_played_free_games: Option<bool>,
    #[prost(bool, optional, tag = "5")]
    pub include_free_sub: Option<bool>,
    #[prost(bool, optional, tag = "6")]
    pub skip_unvetted_apps: Option<bool>,
    #[prost(string, optional, tag = "7")]
    pub language: Option<String>,
    #[prost(bool, optional, tag = "9")]
    pub include_family_licenses: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct OwnedGame {
    #[prost(int32, optional, tag = "1")]
    pub appid: Option<i32>,
    #[prost(string, optional, tag = "2")]
    pub name: Option<String>,
    #[prost(int32, optional, tag = "4")]
    pub playtime_forever: Option<i32>,
    #[prost(string, optional, tag = "5")]
    pub img_icon_url: Option<String>,
    #[prost(bool, optional, tag = "7")]
    pub has_community_visible_stats: Option<bool>,
    #[prost(uint32, optional, tag = "11")]
    pub rtime_last_played: Option<u32>,
    #[prost(bool, optional, tag = "21")]
    pub family_shared: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetOwnedGamesResponse {
    #[prost(uint32, optional, tag = "1")]
    pub game_count: Option<u32>,
    #[prost(message, repeated, tag = "2")]
    pub games: Vec<OwnedGame>,
}

// The store's details (`steammessages_storebrowse.steamclient.proto`).

#[derive(Clone, PartialEq, Message)]
pub(crate) struct StoreItemId {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct StoreBrowseContext {
    #[prost(string, optional, tag = "1")]
    pub language: Option<String>,
    #[prost(string, optional, tag = "3")]
    pub country_code: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct StoreBrowseItemDataRequest {
    #[prost(bool, optional, tag = "1")]
    pub include_assets: Option<bool>,
    #[prost(bool, optional, tag = "3")]
    pub include_platforms: Option<bool>,
    #[prost(bool, optional, tag = "10")]
    pub include_basic_info: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetItemsRequest {
    #[prost(message, repeated, tag = "1")]
    pub ids: Vec<StoreItemId>,
    #[prost(message, optional, tag = "2")]
    pub context: Option<StoreBrowseContext>,
    #[prost(message, optional, tag = "3")]
    pub data_request: Option<StoreBrowseItemDataRequest>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct StoreAssets {
    #[prost(string, optional, tag = "1")]
    pub asset_url_format: Option<String>,
    #[prost(string, optional, tag = "3")]
    pub small_capsule: Option<String>,
    #[prost(string, optional, tag = "4")]
    pub header: Option<String>,
    #[prost(string, optional, tag = "9")]
    pub library_capsule: Option<String>,
    #[prost(string, optional, tag = "10")]
    pub library_capsule_2x: Option<String>,
    #[prost(string, optional, tag = "11")]
    pub library_hero: Option<String>,
    #[prost(string, optional, tag = "12")]
    pub library_hero_2x: Option<String>,
    #[prost(string, optional, tag = "13")]
    pub community_icon: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct StoreBasicInfo {
    #[prost(string, optional, tag = "1")]
    pub short_description: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct StorePlatforms {
    #[prost(bool, optional, tag = "1")]
    pub windows: Option<bool>,
    #[prost(bool, optional, tag = "2")]
    pub mac: Option<bool>,
    #[prost(bool, optional, tag = "3")]
    pub steamos_linux: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct StoreItem {
    #[prost(uint32, optional, tag = "3")]
    pub success: Option<u32>,
    #[prost(bool, optional, tag = "4")]
    pub visible: Option<bool>,
    #[prost(string, optional, tag = "6")]
    pub name: Option<String>,
    #[prost(string, optional, tag = "7")]
    pub store_url_path: Option<String>,
    #[prost(uint32, optional, tag = "9")]
    pub appid: Option<u32>,
    #[prost(int32, optional, tag = "10")]
    pub r#type: Option<i32>,
    #[prost(message, optional, tag = "24")]
    pub basic_info: Option<StoreBasicInfo>,
    #[prost(message, optional, tag = "30")]
    pub assets: Option<StoreAssets>,
    #[prost(message, optional, tag = "32")]
    pub platforms: Option<StorePlatforms>,
    #[prost(message, optional, tag = "40")]
    pub best_purchase_option: Option<StorePurchaseOption>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct StorePurchaseOption {
    #[prost(string, optional, tag = "8")]
    pub formatted_final_price: Option<String>,
    #[prost(string, optional, tag = "9")]
    pub formatted_original_price: Option<String>,
    #[prost(int32, optional, tag = "10")]
    pub discount_pct: Option<i32>,
    #[prost(message, repeated, tag = "20")]
    pub active_discounts: Vec<StoreDiscount>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct StoreDiscount {
    #[prost(uint32, optional, tag = "3")]
    pub discount_end_date: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetWishlistRequest {
    #[prost(fixed64, optional, tag = "1")]
    pub steamid: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetWishlistResponse {
    #[prost(message, repeated, tag = "1")]
    pub items: Vec<WishlistEntry>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct WishlistEntry {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub priority: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    pub date_added: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetItemsResponse {
    #[prost(message, repeated, tag = "1")]
    pub store_items: Vec<StoreItem>,
}

// Product info (`steammessages_clientserver_appinfo.proto`).

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PicsAccessTokenRequest {
    #[prost(uint32, repeated, packed = "false", tag = "2")]
    pub appids: Vec<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PicsAppToken {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(uint64, optional, tag = "2")]
    pub access_token: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PicsAccessTokenResponse {
    #[prost(message, repeated, tag = "3")]
    pub app_access_tokens: Vec<PicsAppToken>,
    #[prost(uint32, repeated, tag = "4")]
    pub app_denied_tokens: Vec<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PicsAppRequest {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(uint64, optional, tag = "2")]
    pub access_token: Option<u64>,
}

/// The account's licenses, sent once as it signs on
/// (`CMsgClientLicenseList`).
#[derive(Clone, PartialEq, Message)]
pub(crate) struct ClientLicenseList {
    #[prost(int32, optional, tag = "1")]
    pub eresult: Option<i32>,
    #[prost(message, repeated, tag = "2")]
    pub licenses: Vec<License>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct License {
    #[prost(uint32, optional, tag = "1")]
    pub package_id: Option<u32>,
    #[prost(uint64, optional, tag = "17")]
    pub access_token: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PicsPackageRequest {
    #[prost(uint32, optional, tag = "1")]
    pub packageid: Option<u32>,
    #[prost(uint64, optional, tag = "2")]
    pub access_token: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PicsPackageInfo {
    #[prost(uint32, optional, tag = "1")]
    pub packageid: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "5")]
    pub buffer: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PicsProductInfoRequest {
    #[prost(message, repeated, tag = "1")]
    pub packages: Vec<PicsPackageRequest>,
    #[prost(message, repeated, tag = "2")]
    pub apps: Vec<PicsAppRequest>,
    #[prost(bool, optional, tag = "3")]
    pub meta_data_only: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PicsAppInfo {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub change_number: Option<u32>,
    #[prost(bool, optional, tag = "3")]
    pub missing_token: Option<bool>,
    #[prost(bytes = "vec", optional, tag = "4")]
    pub sha: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "5")]
    pub buffer: Option<Vec<u8>>,
    #[prost(uint32, optional, tag = "7")]
    pub size: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PicsProductInfoResponse {
    #[prost(message, repeated, tag = "1")]
    pub apps: Vec<PicsAppInfo>,
    #[prost(uint32, repeated, tag = "2")]
    pub unknown_appids: Vec<u32>,
    #[prost(message, repeated, tag = "3")]
    pub packages: Vec<PicsPackageInfo>,
    #[prost(bool, optional, tag = "6")]
    pub response_pending: Option<bool>,
    #[prost(string, optional, tag = "8")]
    pub http_host: Option<String>,
}

// Content (`steammessages_clientserver_2.proto`,
// `steammessages_contentsystem.steamclient.proto`).

#[derive(Clone, PartialEq, Message)]
pub(crate) struct CheckAppBetaPassword {
    #[prost(uint32, optional, tag = "1")]
    pub app_id: Option<u32>,
    #[prost(string, optional, tag = "2")]
    pub betapassword: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct CheckAppBetaPasswordResponse {
    #[prost(int32, optional, tag = "1")]
    pub eresult: Option<i32>,
    #[prost(message, repeated, tag = "4")]
    pub betapasswords: Vec<BetaPassword>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct BetaPassword {
    #[prost(string, optional, tag = "1")]
    pub betaname: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub betapassword: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PicsPrivateBetaRequest {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(uint64, optional, tag = "2")]
    pub access_token: Option<u64>,
    #[prost(string, optional, tag = "3")]
    pub beta_name: Option<String>,
    #[prost(bytes = "vec", optional, tag = "4")]
    pub password_hash: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PicsPrivateBetaResponse {
    #[prost(int32, optional, tag = "1")]
    pub eresult: Option<i32>,
    #[prost(bytes = "vec", optional, tag = "2")]
    pub depot_section: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetDepotDecryptionKey {
    #[prost(uint32, optional, tag = "1")]
    pub depot_id: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub app_id: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetDepotDecryptionKeyResponse {
    #[prost(int32, optional, tag = "1")]
    pub eresult: Option<i32>,
    #[prost(uint32, optional, tag = "2")]
    pub depot_id: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "3")]
    pub depot_encryption_key: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetServersForSteamPipeRequest {
    #[prost(uint32, optional, tag = "1")]
    pub cell_id: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub max_servers: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct ContentServerInfo {
    #[prost(string, optional, tag = "1")]
    pub r#type: Option<String>,
    #[prost(int32, optional, tag = "4")]
    pub load: Option<i32>,
    #[prost(float, optional, tag = "5")]
    pub weighted_load: Option<f32>,
    #[prost(bool, optional, tag = "7")]
    pub steam_china_only: Option<bool>,
    #[prost(string, optional, tag = "8")]
    pub host: Option<String>,
    #[prost(string, optional, tag = "9")]
    pub vhost: Option<String>,
    #[prost(bool, optional, tag = "10")]
    pub use_as_proxy: Option<bool>,
    #[prost(string, optional, tag = "12")]
    pub https_support: Option<String>,
    #[prost(uint32, repeated, tag = "13")]
    pub allowed_app_ids: Vec<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetServersForSteamPipeResponse {
    #[prost(message, repeated, tag = "1")]
    pub servers: Vec<ContentServerInfo>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetManifestRequestCodeRequest {
    #[prost(uint32, optional, tag = "1")]
    pub app_id: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub depot_id: Option<u32>,
    #[prost(uint64, optional, tag = "3")]
    pub manifest_id: Option<u64>,
    #[prost(string, optional, tag = "4")]
    pub app_branch: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetManifestRequestCodeResponse {
    #[prost(uint64, optional, tag = "1")]
    pub manifest_request_code: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetCdnAuthTokenRequest {
    #[prost(uint32, optional, tag = "1")]
    pub depot_id: Option<u32>,
    #[prost(string, optional, tag = "2")]
    pub host_name: Option<String>,
    #[prost(uint32, optional, tag = "3")]
    pub app_id: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetCdnAuthTokenResponse {
    #[prost(string, optional, tag = "1")]
    pub token: Option<String>,
}

// A depot's manifest (`content_manifest.proto`).

#[derive(Clone, PartialEq, Message)]
pub(crate) struct ManifestChunk {
    #[prost(bytes = "vec", optional, tag = "1")]
    pub sha: Option<Vec<u8>>,
    #[prost(fixed32, optional, tag = "2")]
    pub crc: Option<u32>,
    #[prost(uint64, optional, tag = "3")]
    pub offset: Option<u64>,
    #[prost(uint32, optional, tag = "4")]
    pub cb_original: Option<u32>,
    #[prost(uint32, optional, tag = "5")]
    pub cb_compressed: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct ManifestFile {
    #[prost(string, optional, tag = "1")]
    pub filename: Option<String>,
    #[prost(uint64, optional, tag = "2")]
    pub size: Option<u64>,
    #[prost(uint32, optional, tag = "3")]
    pub flags: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "5")]
    pub sha_content: Option<Vec<u8>>,
    #[prost(message, repeated, tag = "6")]
    pub chunks: Vec<ManifestChunk>,
    #[prost(string, optional, tag = "7")]
    pub linktarget: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct ManifestPayload {
    #[prost(message, repeated, tag = "1")]
    pub mappings: Vec<ManifestFile>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct ManifestMetadata {
    #[prost(uint32, optional, tag = "1")]
    pub depot_id: Option<u32>,
    #[prost(uint64, optional, tag = "2")]
    pub gid_manifest: Option<u64>,
    #[prost(bool, optional, tag = "4")]
    pub filenames_encrypted: Option<bool>,
    #[prost(uint64, optional, tag = "5")]
    pub cb_disk_original: Option<u64>,
    #[prost(uint64, optional, tag = "6")]
    pub cb_disk_compressed: Option<u64>,
}

// Friends (`steammessages_clientserver_friends.proto`).

#[derive(Clone, PartialEq, Message)]
pub(crate) struct FriendEntry {
    #[prost(fixed64, optional, tag = "1")]
    pub ulfriendid: Option<u64>,
    #[prost(uint32, optional, tag = "2")]
    pub efriendrelationship: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct FriendsList {
    #[prost(bool, optional, tag = "1")]
    pub bincremental: Option<bool>,
    #[prost(message, repeated, tag = "2")]
    pub friends: Vec<FriendEntry>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PersonaFriend {
    #[prost(fixed64, optional, tag = "1")]
    pub friendid: Option<u64>,
    #[prost(uint32, optional, tag = "2")]
    pub persona_state: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    pub game_played_app_id: Option<u32>,
    #[prost(string, optional, tag = "15")]
    pub player_name: Option<String>,
    #[prost(bytes = "vec", optional, tag = "31")]
    pub avatar_hash: Option<Vec<u8>>,
    #[prost(uint32, optional, tag = "45")]
    pub last_logoff: Option<u32>,
    #[prost(uint32, optional, tag = "46")]
    pub last_logon: Option<u32>,
    #[prost(string, optional, tag = "55")]
    pub game_name: Option<String>,
    #[prost(fixed64, optional, tag = "56")]
    pub gameid: Option<u64>,
    #[prost(message, repeated, tag = "71")]
    pub rich_presence: Vec<RichPresenceKv>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct RichPresenceKv {
    #[prost(string, optional, tag = "1")]
    pub key: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub value: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct RichPresenceLocalizationRequest {
    #[prost(int32, optional, tag = "1")]
    pub appid: Option<i32>,
    #[prost(string, optional, tag = "2")]
    pub language: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct RichPresenceLocalizationResponse {
    #[prost(message, repeated, tag = "2")]
    pub token_lists: Vec<RichPresenceTokenList>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct RichPresenceTokenList {
    #[prost(string, optional, tag = "1")]
    pub language: Option<String>,
    #[prost(message, repeated, tag = "2")]
    pub tokens: Vec<RichPresenceToken>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct RichPresenceToken {
    #[prost(string, optional, tag = "1")]
    pub name: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub value: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PersonaState {
    #[prost(uint32, optional, tag = "1")]
    pub status_flags: Option<u32>,
    #[prost(message, repeated, tag = "2")]
    pub friends: Vec<PersonaFriend>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct RequestFriendData {
    #[prost(uint32, optional, tag = "1")]
    pub persona_state_requested: Option<u32>,
    #[prost(fixed64, repeated, packed = "false", tag = "2")]
    pub friends: Vec<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct ChangeStatus {
    #[prost(uint32, optional, tag = "1")]
    pub persona_state: Option<u32>,
    #[prost(bool, optional, tag = "5")]
    pub persona_set_by_user: Option<bool>,
    #[prost(bool, optional, tag = "7")]
    pub need_persona_response: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct AddFriend {
    #[prost(fixed64, optional, tag = "1")]
    pub steamid_to_add: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct RemoveFriend {
    #[prost(fixed64, optional, tag = "1")]
    pub friendid: Option<u64>,
}

// Achievements (`steammessages_clientserver_userstats.proto`,
// `steammessages_player.steamclient.proto`).

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetUserStats {
    #[prost(fixed64, optional, tag = "1")]
    pub game_id: Option<u64>,
    #[prost(uint32, optional, tag = "2")]
    pub crc_stats: Option<u32>,
    #[prost(int32, optional, tag = "3")]
    pub schema_local_version: Option<i32>,
    #[prost(fixed64, optional, tag = "4")]
    pub steam_id_for_user: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct AchievementBlock {
    #[prost(uint32, optional, tag = "1")]
    pub achievement_id: Option<u32>,
    #[prost(fixed32, repeated, tag = "2")]
    pub unlock_time: Vec<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetUserStatsResponse {
    #[prost(int32, optional, tag = "2")]
    pub eresult: Option<i32>,
    #[prost(bytes = "vec", optional, tag = "4")]
    pub schema: Option<Vec<u8>>,
    #[prost(message, repeated, tag = "6")]
    pub achievement_blocks: Vec<AchievementBlock>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetGameAchievementsRequest {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(string, optional, tag = "2")]
    pub language: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GameAchievement {
    #[prost(string, optional, tag = "1")]
    pub internal_name: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub localized_name: Option<String>,
    #[prost(string, optional, tag = "3")]
    pub localized_desc: Option<String>,
    #[prost(string, optional, tag = "4")]
    pub icon: Option<String>,
    #[prost(string, optional, tag = "5")]
    pub icon_gray: Option<String>,
    #[prost(bool, optional, tag = "6")]
    pub hidden: Option<bool>,
    #[prost(string, optional, tag = "7")]
    pub player_percent_unlocked: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetGameAchievementsResponse {
    #[prost(message, repeated, tag = "1")]
    pub achievements: Vec<GameAchievement>,
}

// Cloud (`steammessages_cloud.steamclient.proto`).

#[derive(Clone, PartialEq, Message)]
pub(crate) struct AppFileChangelistRequest {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(uint64, optional, tag = "2")]
    pub synced_change_number: Option<u64>,
}

/// Only the change number: the files changed since are skipped.
#[derive(Clone, PartialEq, Message)]
pub(crate) struct AppFileChangelistResponse {
    #[prost(uint64, optional, tag = "1")]
    pub current_change_number: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct EnumerateUserFilesRequest {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(bool, optional, tag = "2")]
    pub extended_details: Option<bool>,
    #[prost(uint32, optional, tag = "3")]
    pub count: Option<u32>,
    #[prost(uint32, optional, tag = "4")]
    pub start_index: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct CloudUserFile {
    #[prost(string, optional, tag = "3")]
    pub filename: Option<String>,
    #[prost(uint64, optional, tag = "4")]
    pub timestamp: Option<u64>,
    #[prost(uint32, optional, tag = "5")]
    pub file_size: Option<u32>,
    #[prost(string, optional, tag = "10")]
    pub file_sha: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct EnumerateUserFilesResponse {
    #[prost(message, repeated, tag = "1")]
    pub files: Vec<CloudUserFile>,
    #[prost(uint32, optional, tag = "2")]
    pub total_files: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct FileDownloadRequest {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(string, optional, tag = "2")]
    pub filename: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct HttpHeader {
    #[prost(string, optional, tag = "1")]
    pub name: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub value: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct FileDownloadResponse {
    #[prost(uint32, optional, tag = "2")]
    pub file_size: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    pub raw_file_size: Option<u32>,
    #[prost(string, optional, tag = "7")]
    pub url_host: Option<String>,
    #[prost(string, optional, tag = "8")]
    pub url_path: Option<String>,
    #[prost(bool, optional, tag = "9")]
    pub use_https: Option<bool>,
    #[prost(message, repeated, tag = "10")]
    pub request_headers: Vec<HttpHeader>,
    #[prost(bool, optional, tag = "11")]
    pub encrypted: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct BeginUploadBatchRequest {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(string, optional, tag = "2")]
    pub machine_name: Option<String>,
    #[prost(string, repeated, tag = "3")]
    pub files_to_upload: Vec<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct BeginUploadBatchResponse {
    #[prost(uint64, optional, tag = "1")]
    pub batch_id: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct BeginFileUploadRequest {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub file_size: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    pub raw_file_size: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "4")]
    pub file_sha: Option<Vec<u8>>,
    #[prost(uint64, optional, tag = "5")]
    pub time_stamp: Option<u64>,
    #[prost(string, optional, tag = "6")]
    pub filename: Option<String>,
    #[prost(uint32, optional, tag = "7")]
    pub platforms_to_sync: Option<u32>,
    #[prost(bool, optional, tag = "10")]
    pub can_encrypt: Option<bool>,
    #[prost(uint64, optional, tag = "13")]
    pub upload_batch_id: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct UploadBlock {
    #[prost(string, optional, tag = "1")]
    pub url_host: Option<String>,
    #[prost(string, optional, tag = "2")]
    pub url_path: Option<String>,
    #[prost(bool, optional, tag = "3")]
    pub use_https: Option<bool>,
    #[prost(int32, optional, tag = "4")]
    pub http_method: Option<i32>,
    #[prost(message, repeated, tag = "5")]
    pub request_headers: Vec<HttpHeader>,
    #[prost(uint64, optional, tag = "6")]
    pub block_offset: Option<u64>,
    #[prost(uint32, optional, tag = "7")]
    pub block_length: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "8")]
    pub explicit_body_data: Option<Vec<u8>>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct BeginFileUploadResponse {
    #[prost(bool, optional, tag = "1")]
    pub encrypt_file: Option<bool>,
    #[prost(message, repeated, tag = "2")]
    pub block_requests: Vec<UploadBlock>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct CommitFileUploadRequest {
    #[prost(bool, optional, tag = "1")]
    pub transfer_succeeded: Option<bool>,
    #[prost(uint32, optional, tag = "2")]
    pub appid: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "3")]
    pub file_sha: Option<Vec<u8>>,
    #[prost(string, optional, tag = "4")]
    pub filename: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct CommitFileUploadResponse {
    #[prost(bool, optional, tag = "1")]
    pub file_committed: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct CompleteUploadBatchRequest {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(uint64, optional, tag = "2")]
    pub batch_id: Option<u64>,
    #[prost(uint32, optional, tag = "3")]
    pub batch_eresult: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetAchievementsProgressRequest {
    #[prost(uint64, optional, tag = "1")]
    pub steamid: Option<u64>,
    #[prost(string, optional, tag = "2")]
    pub language: Option<String>,
    #[prost(uint32, repeated, packed = "false", tag = "3")]
    pub appids: Vec<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct AchievementProgress {
    #[prost(uint32, optional, tag = "1")]
    pub appid: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub unlocked: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    pub total: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetAchievementsProgressResponse {
    #[prost(message, repeated, tag = "1")]
    pub achievement_progress: Vec<AchievementProgress>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetRecentMessagesRequest {
    #[prost(fixed64, optional, tag = "1")]
    pub steamid1: Option<u64>,
    #[prost(fixed64, optional, tag = "2")]
    pub steamid2: Option<u64>,
    #[prost(uint32, optional, tag = "3")]
    pub count: Option<u32>,
    #[prost(bool, optional, tag = "4")]
    pub most_recent_conversation: Option<bool>,
    #[prost(bool, optional, tag = "6")]
    pub bbcode_format: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetRecentMessagesResponse {
    #[prost(message, repeated, tag = "1")]
    pub messages: Vec<FriendMessage>,
    #[prost(bool, optional, tag = "4")]
    pub more_available: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct FriendMessage {
    #[prost(uint32, optional, tag = "1")]
    pub accountid: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub timestamp: Option<u32>,
    #[prost(string, optional, tag = "3")]
    pub message: Option<String>,
    #[prost(uint32, optional, tag = "4")]
    pub ordinal: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct SendFriendMessageRequest {
    #[prost(fixed64, optional, tag = "1")]
    pub steamid: Option<u64>,
    #[prost(int32, optional, tag = "2")]
    pub chat_entry_type: Option<i32>,
    #[prost(string, optional, tag = "3")]
    pub message: Option<String>,
    #[prost(bool, optional, tag = "4")]
    pub contains_bbcode: Option<bool>,
    #[prost(bool, optional, tag = "5")]
    pub echo_to_sender: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct SendFriendMessageResponse {
    #[prost(string, optional, tag = "1")]
    pub modified_message: Option<String>,
    #[prost(uint32, optional, tag = "2")]
    pub server_timestamp: Option<u32>,
    #[prost(string, optional, tag = "4")]
    pub message_without_bb_code: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct AckFriendMessage {
    #[prost(fixed64, optional, tag = "1")]
    pub steamid_partner: Option<u64>,
    #[prost(uint32, optional, tag = "2")]
    pub timestamp: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct IncomingFriendMessage {
    #[prost(fixed64, optional, tag = "1")]
    pub steamid_friend: Option<u64>,
    #[prost(int32, optional, tag = "2")]
    pub chat_entry_type: Option<i32>,
    #[prost(string, optional, tag = "4")]
    pub message: Option<String>,
    #[prost(fixed32, optional, tag = "5")]
    pub rtime32_server_timestamp: Option<u32>,
    #[prost(bool, optional, tag = "7")]
    pub local_echo: Option<bool>,
    #[prost(string, optional, tag = "8")]
    pub message_no_bbcode: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetActiveMessageSessionsRequest {
    #[prost(uint32, optional, tag = "1")]
    pub lastmessage_since: Option<u32>,
    #[prost(bool, optional, tag = "2")]
    pub only_sessions_with_messages: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetActiveMessageSessionsResponse {
    #[prost(message, repeated, tag = "1")]
    pub message_sessions: Vec<FriendMessageSession>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct FriendMessageSession {
    #[prost(uint32, optional, tag = "1")]
    pub accountid_friend: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub last_message: Option<u32>,
    #[prost(uint32, optional, tag = "3")]
    pub last_view: Option<u32>,
    #[prost(uint32, optional, tag = "4")]
    pub unread_message_count: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetMyChatRoomGroupsRequest {}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetMyChatRoomGroupsResponse {
    #[prost(message, repeated, tag = "1")]
    pub chat_room_groups: Vec<ChatRoomSummaryPair>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct ChatRoomSummaryPair {
    #[prost(message, optional, tag = "1")]
    pub user_chat_group_state: Option<UserChatRoomGroupState>,
    #[prost(message, optional, tag = "2")]
    pub group_summary: Option<ChatRoomGroupSummary>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct ChatRoomGroupSummary {
    #[prost(uint64, optional, tag = "1")]
    pub chat_group_id: Option<u64>,
    #[prost(string, optional, tag = "2")]
    pub chat_group_name: Option<String>,
    #[prost(uint32, optional, tag = "3")]
    pub active_member_count: Option<u32>,
    #[prost(uint64, optional, tag = "5")]
    pub default_chat_id: Option<u64>,
    #[prost(message, repeated, tag = "6")]
    pub chat_rooms: Vec<ChatRoomState>,
    #[prost(uint32, repeated, packed = "false", tag = "10")]
    pub top_members: Vec<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct ChatRoomState {
    #[prost(uint64, optional, tag = "1")]
    pub chat_id: Option<u64>,
    #[prost(string, optional, tag = "2")]
    pub chat_name: Option<String>,
    #[prost(uint32, optional, tag = "5")]
    pub time_last_message: Option<u32>,
    #[prost(string, optional, tag = "7")]
    pub last_message: Option<String>,
    #[prost(uint32, optional, tag = "8")]
    pub accountid_last_message: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct UserChatRoomGroupState {
    #[prost(uint64, optional, tag = "1")]
    pub chat_group_id: Option<u64>,
    #[prost(message, repeated, tag = "3")]
    pub user_chat_room_state: Vec<UserChatRoomState>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct UserChatRoomState {
    #[prost(uint64, optional, tag = "1")]
    pub chat_id: Option<u64>,
    #[prost(uint32, optional, tag = "3")]
    pub time_last_ack: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetMessageHistoryRequest {
    #[prost(uint64, optional, tag = "1")]
    pub chat_group_id: Option<u64>,
    #[prost(uint64, optional, tag = "2")]
    pub chat_id: Option<u64>,
    #[prost(uint32, optional, tag = "7")]
    pub max_count: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct GetMessageHistoryResponse {
    #[prost(message, repeated, tag = "1")]
    pub messages: Vec<ChatRoomMessage>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct ChatRoomMessage {
    #[prost(uint32, optional, tag = "1")]
    pub sender: Option<u32>,
    #[prost(uint32, optional, tag = "2")]
    pub server_timestamp: Option<u32>,
    #[prost(string, optional, tag = "3")]
    pub message: Option<String>,
    #[prost(uint32, optional, tag = "4")]
    pub ordinal: Option<u32>,
    #[prost(bool, optional, tag = "6")]
    pub deleted: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct SendChatMessageRequest {
    #[prost(uint64, optional, tag = "1")]
    pub chat_group_id: Option<u64>,
    #[prost(uint64, optional, tag = "2")]
    pub chat_id: Option<u64>,
    #[prost(string, optional, tag = "3")]
    pub message: Option<String>,
    #[prost(bool, optional, tag = "4")]
    pub echo_to_sender: Option<bool>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct SendChatMessageResponse {
    #[prost(string, optional, tag = "1")]
    pub modified_message: Option<String>,
    #[prost(uint32, optional, tag = "2")]
    pub server_timestamp: Option<u32>,
    #[prost(string, optional, tag = "4")]
    pub message_without_bb_code: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct AckChatMessage {
    #[prost(uint64, optional, tag = "1")]
    pub chat_group_id: Option<u64>,
    #[prost(uint64, optional, tag = "2")]
    pub chat_id: Option<u64>,
    #[prost(uint32, optional, tag = "3")]
    pub timestamp: Option<u32>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct IncomingChatMessage {
    #[prost(uint64, optional, tag = "1")]
    pub chat_group_id: Option<u64>,
    #[prost(uint64, optional, tag = "2")]
    pub chat_id: Option<u64>,
    #[prost(fixed64, optional, tag = "3")]
    pub steamid_sender: Option<u64>,
    #[prost(string, optional, tag = "4")]
    pub message: Option<String>,
    #[prost(uint32, optional, tag = "5")]
    pub timestamp: Option<u32>,
    #[prost(string, optional, tag = "9")]
    pub message_no_bbcode: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct LeaveChatRoomGroupRequest {
    #[prost(uint64, optional, tag = "1")]
    pub chat_group_id: Option<u64>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct LeaveChatRoomGroupResponse {}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PlayerNicknameList {
    #[prost(bool, optional, tag = "1")]
    pub removal: Option<bool>,
    #[prost(bool, optional, tag = "2")]
    pub incremental: Option<bool>,
    #[prost(message, repeated, tag = "3")]
    pub nicknames: Vec<PlayerNickname>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct PlayerNickname {
    #[prost(fixed64, optional, tag = "1")]
    pub steamid: Option<u64>,
    #[prost(string, optional, tag = "3")]
    pub nickname: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct SetPlayerNickname {
    #[prost(fixed64, optional, tag = "1")]
    pub steamid: Option<u64>,
    #[prost(string, optional, tag = "2")]
    pub nickname: Option<String>,
}

#[derive(Clone, PartialEq, Message)]
pub(crate) struct SetPlayerNicknameResponse {
    #[prost(uint32, optional, tag = "1")]
    pub eresult: Option<u32>,
}
