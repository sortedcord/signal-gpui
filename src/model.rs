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
    pub sender: String,
    pub sender_name: Option<String>,
}

pub type Cursor = (i64, bool, String);

impl Message {
    pub fn new(timestamp: i64, outgoing: bool, text: String) -> Self {
        Self {
            timestamp,
            outgoing,
            text,
            sender: String::new(),
            sender_name: None,
        }
    }

    pub fn cursor(&self) -> Cursor {
        (self.timestamp, self.outgoing, self.sender.clone())
    }
}

#[derive(Debug)]
pub struct Delivery {
    pub account: Option<String>,
    pub peer: Peer,
    pub change: Change,
}

#[derive(Debug)]
pub enum Change {
    Text(Message),
    Delete {
        timestamp: i64,
        outgoing: bool,
        sender: String,
    },
}

pub fn field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str().filter(|s| !s.trim().is_empty())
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
            timestamp: delete["targetSentTimestamp"]
                .as_i64()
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
        Change::Text(Message {
            timestamp,
            outgoing,
            text: field(data, "message")?.into(),
            sender,
            sender_name,
        })
    };
    Some(Delivery {
        account: field(event, "account").map(str::to_owned),
        peer,
        change,
    })
}

pub fn send_timestamp(value: &Value) -> Option<i64> {
    if let Some(results) = value.get("results") {
        if !results.as_array()?.iter().any(|v| v["type"] == "SUCCESS") {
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
            Change::Text(Message {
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
        data["groupInfo"] = json!({"groupId":"abc", "type":"UPDATE"});
        assert!(delivery(&event).is_none());
    }

    #[test]
    fn parses_sent_sync_and_remote_deletion() {
        let value = json!({"method":"receive","params":{"envelope":{"syncMessage":{"sentMessage":{
            "destinationUuid":"a","message":{"timestamp":12,"message":"hello","expiresInSeconds":0}
        }}}}});
        assert!(matches!(
            delivery(&value).unwrap().change,
            Change::Text(Message { outgoing: true, .. })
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
        let Change::Text(m) = d.change else {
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
            Change::Text(Message { outgoing: true, .. })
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
