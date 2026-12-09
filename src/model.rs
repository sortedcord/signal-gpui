use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub key: String,
    pub address: String,
}

impl Account {
    pub fn parse(v: &Value) -> Option<Self> {
        let number = field(v, "number");
        let aci = field(v, "aci");
        Some(Self {
            key: aci.or(number)?.to_owned(),
            address: number.or(aci)?.to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub number: Option<String>,
}

impl Peer {
    pub fn new(id: &str, name: Option<&str>, number: Option<&str>) -> Self {
        Self {
            id: id.into(),
            name: name.or(number).unwrap_or(id).into(),
            number: number.map(str::to_owned),
        }
    }

    fn group(id: &str, name: Option<&str>) -> Option<Self> {
        if !(1..=128).contains(&id.len())
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        {
            return None;
        }
        Some(Self::new(
            &format!("group:{id}"),
            Some(name.unwrap_or("Signal group")),
            None,
        ))
    }

    pub fn group_id(&self) -> Option<&str> {
        self.id.strip_prefix("group:")
    }

    pub fn contact(v: &Value) -> Option<Self> {
        if ["isBlocked", "isHidden", "unregistered"]
            .iter()
            .any(|key| v[key].as_bool() == Some(true))
        {
            return None;
        }
        let number = field(v, "number");
        let id = field(v, "uuid").or(number)?;
        let name = full_name(v, "nickGivenName", "nickFamilyName")
            .or_else(|| {
                field(v, "nickName")
                    .or_else(|| field(v, "name"))
                    .map(str::to_owned)
            })
            .or_else(|| full_name(v, "givenName", "familyName"))
            .or_else(|| full_name(&v["profile"], "givenName", "familyName"));
        Some(Self::new(id, name.as_deref(), number))
    }
}

#[derive(Clone, Debug)]
pub struct Group {
    pub peer: Peer,
    pub can_send: bool,
}

impl Group {
    pub fn parse(v: &Value, account: &Account) -> Option<Self> {
        if v["isMember"].as_bool() != Some(true)
            || v["isBlocked"].as_bool() == Some(true)
            || v["isTerminated"].as_bool() == Some(true)
        {
            return None;
        }
        let is_self = |member: &Value| {
            field(member, "uuid") == Some(account.key.as_str())
                || field(member, "number") == Some(account.address.as_str())
        };
        let admin = v["members"].as_array().is_some_and(|members| {
            members
                .iter()
                .any(|m| is_self(m) && m["isAdmin"].as_bool() == Some(true))
        }) || v["admins"]
            .as_array()
            .is_some_and(|admins| admins.iter().any(is_self));
        Some(Self {
            peer: Peer::group(field(v, "id")?, field(v, "name"))?,
            can_send: field(v, "permissionSendMessage") != Some("ONLY_ADMINS") || admin,
        })
    }
}

fn full_name(v: &Value, given: &str, family: &str) -> Option<String> {
    let parts = [field(v, given), field(v, family)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join(" "))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub timestamp: i64,
    pub outgoing: bool,
    pub text: String,
    pub attachment: Option<AttachmentKind>,
    pub sender: String,
    pub sender_name: Option<String>,
}

/// A display hint, not a file handle. Discriminants are stored in SQLite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentKind {
    Image = 1,
    Video = 2,
    Audio = 3,
    VoiceNote = 4,
    File = 5,
    Multiple = 6,
}

impl AttachmentKind {
    fn summary(data: &Value) -> Option<Self> {
        // The pinned backend explicitly supplies this flag for ordinary attachments.
        if data["viewOnce"].as_bool() != Some(false) {
            return None;
        }
        let mut kinds = data["attachments"].as_array()?.iter().filter_map(|entry| {
            let mime = field(entry, "contentType")?.trim();
            let (kind, subtype) = mime.split_once('/')?;
            if kind.is_empty()
                || subtype.is_empty()
                || mime.eq_ignore_ascii_case("text/x-signal-plain")
            {
                return None; // signal-cli supplies the long text as the message body.
            }
            Some(if kind.eq_ignore_ascii_case("image") {
                Self::Image
            } else if kind.eq_ignore_ascii_case("video") {
                Self::Video
            } else if kind.eq_ignore_ascii_case("audio") {
                if entry["isVoiceNote"].as_bool() == Some(true) {
                    Self::VoiceNote
                } else {
                    Self::Audio
                }
            } else {
                Self::File
            })
        });
        let first = kinds.next()?;
        Some(if kinds.next().is_some() {
            Self::Multiple
        } else {
            first
        })
    }

    pub fn from_code(code: i64) -> Self {
        match code {
            1 => Self::Image,
            2 => Self::Video,
            3 => Self::Audio,
            4 => Self::VoiceNote,
            6 => Self::Multiple,
            _ => Self::File,
        }
    }
}

pub type Cursor = (i64, bool, String);

impl Message {
    pub fn new(timestamp: i64, outgoing: bool, text: String) -> Self {
        Self {
            timestamp,
            outgoing,
            text,
            attachment: None,
            sender: String::new(),
            sender_name: None,
        }
    }

    pub fn cursor(&self) -> Cursor {
        (self.timestamp, self.outgoing, self.sender.clone())
    }
}

pub struct Delivery {
    pub account: Option<String>,
    pub peer: Peer,
    pub change: Change,
    pub image: Option<crate::media::ImageRef>,
}

#[derive(Debug)]
pub enum Change {
    Message(Message),
    Delete {
        timestamp: i64,
        outgoing: bool,
        sender: String,
    },
}

pub fn field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str().filter(|s| !s.trim().is_empty())
}

pub fn link_uri(result: &Value) -> Option<&str> {
    field(result, "deviceLinkUri").filter(|uri| uri.starts_with("sgnl://"))
}

fn receive_event(v: &Value) -> Option<&Value> {
    if field(v, "method")? != "receive" {
        return None;
    }
    let params = v.get("params")?;
    Some(params.get("result").unwrap_or(params))
}

pub fn group_changed(v: &Value, account: Option<&Account>) -> bool {
    let (Some(event), Some(account)) = (receive_event(v), account) else {
        return false;
    };
    if field(event, "account").is_some_and(|id| id != account.address && id != account.key) {
        return false;
    }
    let paths = [
        "/envelope/dataMessage/groupInfo/type",
        "/envelope/syncMessage/sentMessage/groupInfo/type",
        "/envelope/syncMessage/sentMessage/message/groupInfo/type",
    ];
    paths
        .into_iter()
        .any(|p| event.pointer(p).and_then(Value::as_str) == Some("UPDATE"))
}

pub fn delivery(v: &Value) -> Option<Delivery> {
    let event = receive_event(v)?;
    let envelope = &event["envelope"];
    let sent = envelope
        .pointer("/syncMessage/sentMessage")
        .filter(|v| v.is_object());
    // New signal-cli versions wrap the sent transcript's data; older ones flatten it.
    let data = match sent {
        Some(sent) => sent
            .get("message")
            .filter(|v| v.is_object())
            .unwrap_or(sent),
        None => envelope.get("dataMessage")?,
    };
    if !data.is_object() {
        return None;
    }
    let outgoing = sent.is_some();
    let mut sender = String::new();
    let mut sender_name = None;
    let peer = if let Some(group) = data.get("groupInfo").filter(|v| !v.is_null()) {
        if field(group, "type").is_some_and(|kind| kind != "DELIVER") {
            return None;
        }
        if !outgoing {
            let number = field(envelope, "sourceNumber");
            sender = field(envelope, "sourceUuid")
                .or(number)
                .or_else(|| field(envelope, "source"))?
                .into();
            sender_name = Some(
                field(envelope, "sourceName")
                    .or(number)
                    .unwrap_or("Unknown member")
                    .into(),
            );
        }
        Peer::group(field(group, "groupId")?, field(group, "groupName"))?
    } else if let Some(sent) = sent {
        let number = field(sent, "destinationNumber");
        let id = field(sent, "destinationUuid")
            .or(number)
            .or_else(|| field(sent, "destination"))?;
        Peer::new(id, None, number)
    } else {
        let number = field(envelope, "sourceNumber");
        let id = field(envelope, "sourceUuid")
            .or(number)
            .or_else(|| field(envelope, "source"))?;
        Peer::new(id, field(envelope, "sourceName"), number)
    };
    let change = if let Some(delete) = data.get("remoteDelete").filter(|v| v.is_object()) {
        Change::Delete {
            outgoing,
            sender,
            // signal-cli v0.14.10 emits targetTimestamp and deprecated timestamp.
            timestamp: delete["targetTimestamp"]
                .as_i64()
                .or_else(|| delete["targetSentTimestamp"].as_i64())
                .or_else(|| delete["timestamp"].as_i64())?,
        }
    } else {
        // A missing timer is not proof that the message is safe to retain.
        if data["expiresInSeconds"].as_i64() != Some(0) || data["viewOnce"].as_bool() == Some(true)
        {
            return None;
        }
        let timestamp = data["timestamp"]
            .as_i64()
            .or_else(|| envelope["timestamp"].as_i64())?;
        let text = field(data, "message");
        let attachment = AttachmentKind::summary(data);
        if text.is_none() && attachment.is_none() {
            return None;
        }
        Change::Message(Message {
            timestamp,
            outgoing,
            text: text.unwrap_or_default().into(),
            attachment,
            sender,
            sender_name,
        })
    };
    Some(Delivery {
        account: field(event, "account").map(str::to_owned),
        peer,
        image: match &change {
            Change::Message(message)
                if message.attachment == Some(AttachmentKind::Image)
                    && envelope["editMessage"].is_null()
                    && sent.is_none_or(|sent| sent["editMessage"].is_null())
                    && data["isExpirationUpdate"].as_bool() != Some(true)
                    && data["storyContext"].is_null() =>
            {
                data["attachments"]
                    .as_array()
                    .filter(|list| list.len() == 1)
                    .and_then(|list| crate::media::ImageRef::from_wire(&list[0]))
            }
            _ => None,
        },
        change,
    })
}

pub fn send_timestamp(value: &Value) -> Option<i64> {
    if let Some(results) = value.get("results") {
        let results = results.as_array()?;
        // signal-cli v0.14.10 can acknowledge a send without recipient outcomes.
        // An empty list does not confirm delivery to a recipient.
        if !results.is_empty() && !results.iter().any(|v| v["type"] == "SUCCESS") {
            return None;
        }
    }
    value["timestamp"].as_i64().filter(|&ts| ts > 0)
}

pub fn send_params(account: &Account, peer: &Peer, text: &str) -> Value {
    if let Some(group_id) = peer.group_id() {
        serde_json::json!({"account": account.address, "groupId": group_id, "message": text})
    } else {
        serde_json::json!({"account": account.address, "recipient": [peer.id], "message": text})
    }
}

pub fn partial_send(value: &Value) -> bool {
    value["results"]
        .as_array()
        .is_some_and(|results| results.iter().any(|v| v["type"] != "SUCCESS"))
}

pub fn send_identity_failure(value: &Value) -> bool {
    value["results"]
        .as_array()
        .is_some_and(|results| results.iter().any(|v| v["type"] == "IDENTITY_FAILURE"))
}

pub fn untrusted_send_error(error: &Value) -> bool {
    error["code"].as_i64() == Some(-4) || send_identity_failure(&error["data"]["response"])
}

pub fn send_peer(value: &Value, original: &Peer) -> Peer {
    if original.group_id().is_some() {
        return original.clone();
    }
    let addr = value["results"].as_array().and_then(|results| {
        results
            .iter()
            .find(|v| v["type"] == "SUCCESS")?
            .get("recipientAddress")
    });
    let Some(addr) = addr else {
        return original.clone();
    };
    let id = field(addr, "uuid")
        .or_else(|| field(addr, "number"))
        .unwrap_or(&original.id);
    let number = field(addr, "number").or(original.number.as_deref());
    Peer::new(id, Some(&original.name), number)
}

pub fn address(s: &str) -> Option<Peer> {
    let s = s.trim();
    let compact: String = s
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '(' | ')'))
        .collect();
    if let Some(digits) = compact.strip_prefix('+')
        && (7..=15).contains(&digits.len())
        && !digits.starts_with('0')
        && digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Some(Peer::new(&compact, None, Some(&compact)));
    }
    if let Ok(id) = uuid::Uuid::parse_str(s) {
        return Some(Peer::new(&id.to_string(), None, None));
    }
    let username = s.strip_prefix("u:").unwrap_or(s);
    if let Some((name, suffix)) = username.rsplit_once('.')
        && !name.is_empty()
        && username.len() <= 64
        && suffix.len() >= 2
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && suffix.bytes().all(|b| b.is_ascii_digit())
    {
        return Some(Peer::new(&format!("u:{username}"), Some(username), None));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ACI: &str = "11111111-1111-4111-8111-111111111111";
    const NUMBER: &str = "+12025550100";
    const PEER_ACI: &str = "22222222-2222-4222-8222-222222222222";

    #[test]
    fn v01410_account_discovery_and_link_results() {
        for (number, expected_address) in [(Some(NUMBER), NUMBER), (None, ACI)] {
            // listAccounts wraps this row in an array; finishLink returns the row directly.
            let row = json!({"number":number, "aci":ACI});
            let discovered = json!([row]);
            let account = Account::parse(&discovered[0]).unwrap();
            assert_eq!(account.key, ACI);
            assert_eq!(account.address, expected_address);
            assert_eq!(Account::parse(&row), Some(account));
        }
        let start_link = json!({"deviceLinkUri":"sgnl://linkdevice?uuid=X&pub_key=X"});
        assert_eq!(link_uri(&start_link), start_link["deviceLinkUri"].as_str());
        assert_eq!(
            link_uri(&json!({"deviceLinkUri":"https://example.invalid"})),
            None
        );
    }

    #[test]
    fn v01410_receive_routes_numbered_and_numberless_accounts() {
        for address in [NUMBER, ACI] {
            let event = json!({"jsonrpc":"2.0","method":"receive","params":{
                "subscription":0,"result":{"account":address,"envelope":{"syncMessage":{
                    "sentMessage":{"destinationNumber":null,"destinationUuid":PEER_ACI,
                        "timestamp":12,"message":"Synthetic sync","expiresInSeconds":0}
                }}}
            }});
            let d = delivery(&event).unwrap();
            assert_eq!(d.account.as_deref(), Some(address));
            assert_eq!(d.peer.id, PEER_ACI);
            assert!(matches!(
                d.change,
                Change::Message(Message {
                    outgoing: true,
                    timestamp: 12,
                    ..
                })
            ));
        }
    }

    #[test]
    fn v01410_delivery_keeps_only_attachment_summary_and_message_text() {
        let fields = json!({
            "timestamp":42,"message":null,"expiresInSeconds":0,"viewOnce":false,
            "attachments":[{"id":"fixture-id","filename":"fixture.png","contentType":"image/png",
                            "caption":"Attachment metadata caption","size":400}]
        });
        let direct = json!({"method":"receive","params":{"result":{"account":ACI,"envelope":{
            "sourceUuid":PEER_ACI,"dataMessage":fields
        }}}});
        let d = delivery(&direct).unwrap();
        assert_eq!(d.peer.id, PEER_ACI);
        let mut expected = Message::new(42, false, String::new());
        expected.attachment = Some(AttachmentKind::Image);
        assert!(matches!(d.change, Change::Message(m) if m == expected));

        let mut group = direct;
        let envelope = group.pointer_mut("/params/result/envelope").unwrap();
        let mut data = fields;
        data["message"] = json!("Caption in the message body");
        data["groupInfo"] = json!({"groupId":"Z3JvdXA=","type":"DELIVER"});
        envelope["dataMessage"] = data.clone();
        expected.sender = PEER_ACI.into();
        expected.sender_name = Some("Unknown member".into());
        expected.text = "Caption in the message body".into();
        let d = delivery(&group).unwrap();
        assert_eq!(d.peer.group_id(), Some("Z3JvdXA="));
        assert!(matches!(d.change, Change::Message(m) if m == expected));

        data["destinationUuid"] = json!(PEER_ACI);
        let sent = json!({"method":"receive","params":{"result":{"account":ACI,"envelope":{
            "syncMessage":{"sentMessage":data}
        }}}});
        let d = delivery(&sent).unwrap();
        assert_eq!(d.peer.group_id(), Some("Z3JvdXA="));
        expected.outgoing = true;
        expected.sender.clear();
        expected.sender_name = None;
        assert!(matches!(d.change, Change::Message(m) if m == expected));
    }

    #[test]
    fn attachment_summary_requires_non_ephemeral_supported_metadata() {
        let mut event = json!({"method":"receive","params":{"envelope":{
            "sourceUuid":PEER_ACI,"dataMessage":{
                "timestamp":42,"expiresInSeconds":0,"viewOnce":false
            }
        }}});
        let path = "/params/envelope/dataMessage";
        for (attachments, expected) in [
            (json!([{"contentType":"video/mp4"}]), AttachmentKind::Video),
            (json!([{"contentType":"audio/aac"}]), AttachmentKind::Audio),
            (
                json!([{"contentType":"audio/aac","isVoiceNote":true}]),
                AttachmentKind::VoiceNote,
            ),
            (
                json!([{"contentType":"application/pdf"}]),
                AttachmentKind::File,
            ),
            (
                json!([{"contentType":"image/png"},{"contentType":"audio/aac"}]),
                AttachmentKind::Multiple,
            ),
        ] {
            event.pointer_mut(path).unwrap()["attachments"] = attachments;
            assert!(matches!(
                delivery(&event).unwrap().change,
                Change::Message(m) if m.attachment == Some(expected)
            ));
        }
        event.pointer_mut(path).unwrap()["attachments"] =
            json!([null, {"contentType":"image/"}, {"contentType":"text/x-signal-plain"}]);
        assert!(delivery(&event).is_none());
        event.pointer_mut(path).unwrap()["attachments"] = json!([{"contentType":"image/png"}]);
        let plain = event.clone();
        for (name, value) in [
            ("viewOnce", json!(true)),
            ("viewOnce", Value::Null),
            ("viewOnce", json!("false")),
            ("expiresInSeconds", json!(60)),
            ("expiresInSeconds", Value::Null),
        ] {
            let mut event = plain.clone();
            event.pointer_mut(path).unwrap()[name] = value;
            assert!(delivery(&event).is_none());
        }
    }

    #[test]
    fn v01410_remote_delete_prefers_canonical_target_and_keeps_group_sender() {
        for fields in [
            json!({"targetTimestamp":12}),
            json!({"targetTimestamp":12,"timestamp":13}),
        ] {
            let event = json!({"jsonrpc":"2.0","method":"receive","params":{
                "subscription":0,"result":{"account":ACI,"envelope":{
                    "sourceUuid":PEER_ACI,"dataMessage":{
                        "timestamp":42,"groupInfo":{"groupId":"Z3JvdXA=","type":"DELIVER"},
                        "remoteDelete":fields
                    }
                }}
            }});
            let d = delivery(&event).unwrap();
            assert_eq!(d.peer.group_id(), Some("Z3JvdXA="));
            assert!(
                matches!(d.change, Change::Delete { timestamp: 12, outgoing: false, sender }
                if sender == PEER_ACI)
            );
        }
    }

    #[test]
    fn v01410_send_results_canonicalize_direct_peer_and_keep_partial_group() {
        let account = Account::parse(&json!({"number":null,"aci":ACI})).unwrap();
        let direct = address("+12025550101").unwrap();
        assert_eq!(
            send_params(&account, &direct, "test"),
            json!({"account":ACI,"recipient":[direct.id],"message":"test"})
        );
        let success = json!({"timestamp":42,"results":[
            {"type":"SUCCESS","recipientAddress":{"uuid":PEER_ACI,"number":direct.id,"username":null}}
        ]});
        assert_eq!(send_timestamp(&success), Some(42));
        assert_eq!(send_peer(&success, &direct).id, PEER_ACI);
        assert!(!partial_send(&success));

        let group = Peer::group("Z3JvdXA=", None).unwrap();
        let mut mixed = success;
        mixed["results"][0]["groupId"] = json!("Z3JvdXA=");
        mixed["results"].as_array_mut().unwrap().push(json!({
            "type":"NETWORK_FAILURE","groupId":"Z3JvdXA=",
            "recipientAddress":{"uuid":"33333333-3333-4333-8333-333333333333","number":null,"username":null}
        }));
        assert_eq!(send_timestamp(&mixed), Some(42));
        assert!(partial_send(&mixed));
        assert_eq!(send_peer(&mixed, &group), group);

        mixed["results"][0]["type"] = json!("NETWORK_FAILURE");
        assert_eq!(send_timestamp(&mixed), None);
    }

    #[test]
    fn v01410_send_accepts_an_empty_recipient_result_list() {
        let result = json!({"timestamp":42,"results":[]});
        assert_eq!(send_timestamp(&result), Some(42));
        assert!(!partial_send(&result));
        let peer = Peer::new(PEER_ACI, None, None);
        assert_eq!(send_peer(&result, &peer), peer);
        for invalid in [
            json!({"timestamp":0,"results":[]}),
            json!({"results":[]}),
            json!({"timestamp":42,"results":null}),
            json!({"timestamp":42,"results":{}}),
            json!({"timestamp":42,"results":[{"type":"NETWORK_FAILURE"}]}),
        ] {
            assert_eq!(send_timestamp(&invalid), None);
        }
    }

    #[test]
    fn parses_notifications_and_ignores_unhandled_messages() {
        let mut event = json!({"method":"receive","params":{"result":{"account":"me","envelope":{
            "sourceUuid":"a","sourceName":"Alice","dataMessage":{"timestamp":12,"message":"hello","expiresInSeconds":0}
        }}}});
        let d = delivery(&event).unwrap();
        assert_eq!(d.account.as_deref(), Some("me"));
        assert_eq!(d.peer.id, "a");
        assert!(matches!(
            d.change,
            Change::Message(Message {
                outgoing: false,
                timestamp: 12,
                ..
            })
        ));
        let data = event
            .pointer_mut("/params/result/envelope/dataMessage")
            .unwrap();
        data["expiresInSeconds"] = json!(10);
        assert!(delivery(&event).is_none());
        let data = event
            .pointer_mut("/params/result/envelope/dataMessage")
            .unwrap();
        data["expiresInSeconds"] = json!(0);
        data["viewOnce"] = json!(true);
        assert!(delivery(&event).is_none());
        let data = event
            .pointer_mut("/params/result/envelope/dataMessage")
            .unwrap();
        data["viewOnce"] = json!(false);
        data["groupInfo"] = json!({"groupId":"abc", "type":"UPDATE"});
        assert!(delivery(&event).is_none());
    }

    #[test]
    fn identifies_structured_trust_failures_without_using_rpc_error_text() {
        assert!(untrusted_send_error(&json!({"code":-4})));
        let outcome = json!({"timestamp":42,"results":[{"type":"IDENTITY_FAILURE"}]});
        assert!(untrusted_send_error(
            &json!({"code":-1,"data":{"response":outcome}})
        ));
        assert!(send_identity_failure(&outcome));
        assert_eq!(send_timestamp(&outcome), None);
        assert!(!untrusted_send_error(
            &json!({"code":-3,"message":"Untrusted fixture"})
        ));
    }

    #[test]
    fn parses_sent_sync_and_remote_deletion() {
        let value = json!({"method":"receive","params":{"envelope":{"syncMessage":{"sentMessage":{
            "destinationUuid":"a","message":{"timestamp":12,"message":"hello","expiresInSeconds":0}
        }}}}});
        assert!(matches!(
            delivery(&value).unwrap().change,
            Change::Message(Message { outgoing: true, .. })
        ));
        let value = json!({"method":"receive","params":{"envelope":{"sourceUuid":"a","dataMessage":{
            "remoteDelete":{"targetSentTimestamp":12}
        }}}});
        assert!(matches!(
            delivery(&value).unwrap().change,
            Change::Delete {
                timestamp: 12,
                outgoing: false,
                ..
            }
        ));
    }

    #[test]
    fn routes_group_messages_and_sync_by_group_instead_of_sender() {
        let v = json!({"method":"receive","params":{"envelope":{
            "sourceUuid":"alice", "sourceName":"Alice", "dataMessage":{
                "groupInfo":{"groupId":"Z3JvdXA=", "groupName":"Weekend", "type":"DELIVER"},
                "timestamp":42, "expiresInSeconds":0, "message":"Hello group"
            }
        }}});
        let d = delivery(&v).unwrap();
        assert_eq!(d.peer.group_id(), Some("Z3JvdXA="));
        assert_eq!(d.peer.name, "Weekend");
        let Change::Message(m) = d.change else {
            panic!("expected text")
        };
        assert_eq!(m.sender, "alice");
        assert_eq!(m.sender_name.as_deref(), Some("Alice"));
        let value = json!({"method":"receive", "params":{"envelope":{"syncMessage":{"sentMessage":{
            "destination":null, "groupInfo":{"groupId":"Z3JvdXA=", "type":"DELIVER"},
            "timestamp":43, "expiresInSeconds":0, "message":"Synced group text"
        }}}}});
        let synced = delivery(&value).unwrap();
        assert_eq!(synced.peer.id, d.peer.id);
        assert!(matches!(
            synced.change,
            Change::Message(Message { outgoing: true, .. })
        ));
        assert_eq!(
            send_peer(
                &json!({"results":[{"type":"SUCCESS", "recipientAddress":{"uuid":"alice"}}]}),
                &d.peer
            ),
            d.peer
        );
    }

    #[test]
    fn lists_joined_groups_and_routes_sends_respecting_admin_permissions() {
        let a = Account {
            key: "aci".into(),
            address: "+12025550100".into(),
        };
        let mut row =
            json!({"id":"Z3JvdXA=", "isMember":true, "permissionSendMessage":"ONLY_ADMINS"});
        let group = Group::parse(&row, &a).unwrap();
        assert!(!group.can_send);
        row["members"] = json!([{"uuid":"aci", "isAdmin":true}]);
        assert!(Group::parse(&row, &a).unwrap().can_send);
        row["isBlocked"] = json!(true);
        assert!(Group::parse(&row, &a).is_none());
        assert_eq!(
            send_params(&a, &group.peer, "hello"),
            json!({"account":a.address,"groupId":"Z3JvdXA=","message":"hello"})
        );
        let result =
            json!({"timestamp":3,"results":[{"type":"SUCCESS"},{"type":"NETWORK_FAILURE"}]});
        assert_eq!(send_timestamp(&result), Some(3));
        assert!(partial_send(&result));
    }

    #[test]
    fn validates_recipients_and_send_status() {
        assert_eq!(address("+1 (202) 555-0177").unwrap().id, "+12025550177");
        assert_eq!(address("artist.01").unwrap().id, "u:artist.01");
        assert!(address("abc").is_none());
        assert!(
            send_timestamp(&json!({"timestamp":42,"results":[{"type":"IDENTITY_FAILURE"}]}))
                .is_none()
        );
        assert_eq!(
            send_timestamp(&json!({"timestamp":42,"results":[{"type":"SUCCESS"}]})),
            Some(42)
        );
    }
}
