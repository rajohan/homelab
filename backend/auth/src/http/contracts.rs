//! JSON and query contracts used by the identity service and its browser clients.
#[path = "shared.rs"]
mod shared;
use super::*;
use schemars::{
    JsonSchema, Schema, SchemaGenerator, generate::SchemaSettings, json_schema,
};
use serde::Serialize;
pub(crate) use shared::{ErrorBody, FactorKind, Session};

pub(super) fn utf16<const MIN: usize, const MAX: usize>(
    _: &mut SchemaGenerator,
) -> Schema {
    json_schema!({"type":"string","x-minUtf16Length":MIN,"maxLength":MAX,"x-maxUtf16Length":MAX})
}
pub(crate) const PASSWORD_MIN: usize = 12;
pub(crate) const PASSWORD_MAX: usize = 256;
pub(super) fn password(generator: &mut SchemaGenerator) -> Schema {
    utf16::<PASSWORD_MIN, PASSWORD_MAX>(generator)
}

pub(super) fn nullable_client_id(generator: &mut SchemaGenerator) -> Schema {
    json_schema!({"anyOf":[utf16::<1,100>(generator),{"type":"null"}]})
}
fn webauthn_type(name: &str) -> Schema {
    json_schema!({"type":"object","tsType":format!("import(\"@simplewebauthn/browser\").{name}")})
}
pub(super) fn registration_response(_: &mut SchemaGenerator) -> Schema {
    webauthn_type("RegistrationResponseJSON")
}
pub(super) fn authentication_response(_: &mut SchemaGenerator) -> Schema {
    webauthn_type("AuthenticationResponseJSON")
}
pub(crate) fn registration_options(_: &mut SchemaGenerator) -> Schema {
    webauthn_type("PublicKeyCredentialCreationOptionsJSON")
}
pub(crate) fn authentication_options(_: &mut SchemaGenerator) -> Schema {
    webauthn_type("PublicKeyCredentialRequestOptionsJSON")
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Ack {
    pub ok: bool,
}
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Redirect {
    pub redirect: String,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SignedIn {
    pub mfa_required: bool,
}
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PublicMessage<'a> {
    pub message: &'a str,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SessionId {
    pub user_id: Uuid,
    pub session_id: Uuid,
}
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Revocations {
    pub revoked: usize,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Recovery {
    pub recovery_codes: Vec<String>,
}
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TotpSetup {
    pub token: String,
    pub secret: String,
    pub uri: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct UserInfo {
    pub id: Uuid,
    pub username: String,
    pub email: String,
    pub email_verified: bool,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct FactorInfo {
    id: Uuid,
    kind: FactorKind,
    label: String,
    created_at: String,
    last_used_at: Option<String>,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SessionInfo {
    id: Uuid,
    user_agent: String,
    created_at: String,
    last_seen_at: String,
    expires_at: String,
    current: bool,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ApplicationInfo {
    id: String,
    name: String,
    scopes: Vec<String>,
    approved_at: String,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AccountInfo {
    user: UserInfo,
    factors: Vec<FactorInfo>,
    sessions: Vec<SessionInfo>,
    applications: Vec<ApplicationInfo>,
    recovery_codes_remaining: i64,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ActivityEvent {
    pub id: Uuid,
    pub event: String,
    pub account: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ActivityPage {
    pub events: Vec<ActivityEvent>,
    pub next_cursor: Option<String>,
}

pub(crate) fn input<T: JsonSchema>() -> Schema {
    SchemaSettings::draft2020_12()
        .for_deserialize()
        .into_generator()
        .into_root_schema_for::<T>()
}
pub(crate) fn output<T: JsonSchema>() -> Schema {
    SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<T>()
}
pub(crate) fn endpoint<I: JsonSchema, O: JsonSchema>(
    name: &str,
    method: &str,
    path: &str,
) -> Value {
    json!({"name":name, "method":method, "path":path, "inputSchema":input::<I>(),"outputSchema":output::<O>()})
}

macro_rules! mutations {
    ($($id:ident $name:literal $path:literal : $input:ty => $output:ty),* $(,)?) => {
        $(pub(super) const $id:&str=$path;)*
        fn posts()->Vec<Value> {vec![$(endpoint::<$input,$output>($name,"POST",concat!("/api/",$path))),*]}
    }
}
mutations! {
    LOGOUT "authLogout" "logout": Empty => Ack,
    REQUEST_RESET "authRequestReset" "password/request-reset": Username => PublicMessage,
    RESET "authResetPassword" "password/reset": Reset => Ack,
    VERIFY_EMAIL "authVerifyEmail" "email/verify": Token => Ack,
    HANDOFF "authSsoComplete" "sso/complete": Handoff => Redirect,
    RESTART "authRestart" "sign-in/restart": Restart => Redirect,
    EMAIL "authChangeEmail" "account/email": Mailbox => Ack,
    PASSWORD "authChangePassword" "account/password": ChangePassword => Ack,
    DISABLE_MFA "authDisableMfa" "account/mfa/disable": Password => Ack,
    PROOF_PASSWORD "authProvePassword" "account/proof/password": Password => Ack,
    PROOF_TOTP "authProveTotp" "account/proof/totp": Code => Ack,
    PROOF_RECOVERY "authProveRecovery" "account/proof/recovery": Code => Ack,
    ACCESS "authAuthorize" "account/authorize": Empty => SessionId,
    REMOVE_APPLICATION "authRevokeApplication" "account/application/revoke": Application => Ack,
    REMOVE_FACTOR "authRemoveFactor" "account/factor/remove": Ident => Ack,
    ROTATE_CODES "authRotateRecovery" "account/recovery/rotate": Empty => Recovery,
    TOTP_BEGIN "authBeginTotp" "account/totp/begin": Label => TotpSetup,
    TOTP_FINISH "authFinishTotp" "account/totp/finish": Finish => Recovery,
    KEY_BEGIN "authBeginRegistration" "account/webauthn/begin": Empty => crate::webauthn::RegistrationOptions,
    KEY_FINISH "authFinishRegistration" "account/webauthn/finish": KeyEnrollment => Recovery,
    PROOF_KEY_BEGIN "authBeginAssertion" "account/proof/webauthn/begin": Empty => crate::webauthn::AuthenticationOptions,
    PROOF_KEY_FINISH "authFinishAssertion" "account/proof/webauthn/finish": KeyProof => Ack,
    SESSION_REVOKE "authRevokeSession" "account/session/revoke": Ident => Ack,
    REVOKE_OTHERS "authRevokeOthers" "account/sessions/revoke-others": Empty => Revocations,
    REVOKE_ALL "authRevokeAll" "account/sessions/revoke-all": Empty => Ack,
}

pub(super) const LOGIN: &str = "login";
pub(crate) const SESSION: &str = "/api/session";
pub(crate) const ACCOUNT: &str = "/api/account";
pub(crate) const ACTIVITY: &str = "/api/account/activity";
pub(crate) fn catalog() -> Vec<Value> {
    let mut operations = posts();
    let mut login =
        endpoint::<Login, SignedIn>("authLogin", "POST", &format!("/api/{LOGIN}"));
    login["passwordPolicy"] =
        json!({"minimumLength":PASSWORD_MIN,"maximumLength":PASSWORD_MAX});
    operations.extend([
        login,
        crate::oidc::interaction::operation(),
        endpoint::<Empty,Session>("authSession","GET",SESSION),
        endpoint::<Empty,AccountInfo>("authAccount","GET",ACCOUNT),
        json!({"name":"authActivity","method":"GET","path":ACTIVITY,"querySchema":input::<crate::activity::Query>(),"outputSchema":output::<ActivityPage>()}),
        json!({"name":"authError","outputSchema":output::<ErrorBody>()}),
    ]);
    operations
}
