use calcite_nbt::{Compound, Tag};

use super::audience;
use super::events::{CONFIGURATION, CUSTOM_CLICK_EVENT};
use crate::java::arg;
use crate::vm::{Data, Execution, Fault, Member, Result, Value};
use crate::{Plugins, Sender, Server};

pub(super) const DIALOG: &str = "io/papermc/paper/dialog/Dialog";
const OPTIONS: &str = "net/kyori/adventure/text/event/ClickCallback$Options";
const OPTIONS_BUILDER: &str = "net/kyori/adventure/text/event/ClickCallback$Options$Builder";
const CALLBACKS: &str = "io/calcite/dialog/ClickCallbacks";
const CALLBACK_KEY: &str = "paper:click_callback";
pub(super) const DIALOG_LIKE: &str = "net/kyori/adventure/dialog/DialogLike";
pub(super) const FACTORY: &str = "io/papermc/paper/registry/RegistryBuilderFactory";
pub(super) const REGISTRY_BUILDER: &str = "io/papermc/paper/registry/RegistryBuilder";
pub(super) const ENTRY_BUILDER: &str = "io/papermc/paper/registry/data/dialog/DialogRegistryEntry$Builder";
pub(super) const BASE: &str = "io/papermc/paper/registry/data/dialog/DialogBase";
pub(super) const BASE_BUILDER: &str = "io/papermc/paper/registry/data/dialog/DialogBase$Builder";
pub(super) const AFTER_ACTION: &str = "io/papermc/paper/registry/data/dialog/DialogBase$DialogAfterAction";
pub(super) const ACTION_BUTTON: &str = "io/papermc/paper/registry/data/dialog/ActionButton";
pub(super) const ACTION_BUTTON_BUILDER: &str = "io/papermc/paper/registry/data/dialog/ActionButton$Builder";
pub(super) const ACTION: &str = "io/papermc/paper/registry/data/dialog/action/DialogAction";
pub(super) const CUSTOM_CLICK_ACTION: &str = "io/papermc/paper/registry/data/dialog/action/DialogAction$CustomClickAction";
pub(super) const COMMAND_TEMPLATE_ACTION: &str = "io/papermc/paper/registry/data/dialog/action/DialogAction$CommandTemplateAction";
pub(super) const STATIC_ACTION: &str = "io/papermc/paper/registry/data/dialog/action/DialogAction$StaticAction";
pub(super) const BODY: &str = "io/papermc/paper/registry/data/dialog/body/DialogBody";
pub(super) const PLAIN_BODY: &str = "io/papermc/paper/registry/data/dialog/body/PlainMessageDialogBody";
pub(super) const ITEM_BODY: &str = "io/papermc/paper/registry/data/dialog/body/ItemDialogBody";
pub(super) const ITEM_BODY_BUILDER: &str = "io/papermc/paper/registry/data/dialog/body/ItemDialogBody$Builder";
pub(super) const INPUT: &str = "io/papermc/paper/registry/data/dialog/input/DialogInput";
pub(super) const TEXT_INPUT: &str = "io/papermc/paper/registry/data/dialog/input/TextDialogInput";
pub(super) const TEXT_INPUT_BUILDER: &str = "io/papermc/paper/registry/data/dialog/input/TextDialogInput$Builder";
pub(super) const TEXT_MULTILINE: &str = "io/papermc/paper/registry/data/dialog/input/TextDialogInput$MultilineOptions";
pub(super) const BOOL_INPUT: &str = "io/papermc/paper/registry/data/dialog/input/BooleanDialogInput";
pub(super) const BOOL_INPUT_BUILDER: &str = "io/papermc/paper/registry/data/dialog/input/BooleanDialogInput$Builder";
pub(super) const RANGE_INPUT: &str = "io/papermc/paper/registry/data/dialog/input/NumberRangeDialogInput";
pub(super) const RANGE_INPUT_BUILDER: &str = "io/papermc/paper/registry/data/dialog/input/NumberRangeDialogInput$Builder";
pub(super) const OPTION_INPUT: &str = "io/papermc/paper/registry/data/dialog/input/SingleOptionDialogInput";
pub(super) const OPTION_INPUT_BUILDER: &str = "io/papermc/paper/registry/data/dialog/input/SingleOptionDialogInput$Builder";
pub(super) const OPTION_ENTRY: &str = "io/papermc/paper/registry/data/dialog/input/SingleOptionDialogInput$OptionEntry";
pub(super) const DIALOG_TYPE: &str = "io/papermc/paper/registry/data/dialog/type/DialogType";
pub(super) const MULTI_ACTION: &str = "io/papermc/paper/registry/data/dialog/type/MultiActionType";
pub(super) const MULTI_ACTION_BUILDER: &str = "io/papermc/paper/registry/data/dialog/type/MultiActionType$Builder";
pub(super) const NOTICE: &str = "io/papermc/paper/registry/data/dialog/type/NoticeType";
pub(super) const CONFIRMATION: &str = "io/papermc/paper/registry/data/dialog/type/ConfirmationType";
pub(super) const DIALOG_LIST: &str = "io/papermc/paper/registry/data/dialog/type/DialogListType";
pub(super) const DIALOG_LIST_BUILDER: &str = "io/papermc/paper/registry/data/dialog/type/DialogListType$Builder";
pub(super) const SERVER_LINKS: &str = "io/papermc/paper/registry/data/dialog/type/ServerLinksType";
pub(super) const SERVER_LINKS_BUILDER: &str = "io/papermc/paper/registry/data/dialog/type/ServerLinksType$Builder";
pub(super) const BINARY_TAG_HOLDER: &str = "net/kyori/adventure/nbt/api/BinaryTagHolder";
pub(super) const RESPONSE_VIEW: &str = "io/papermc/paper/dialog/DialogResponseView";
pub(super) const COMMON_CONN: &str = "io/papermc/paper/connection/PlayerCommonConnection";
pub(super) const GAME_CONN: &str = "io/papermc/paper/connection/PlayerGameConnection";

pub(super) fn native(class: &str) -> bool {
    matches!(
        class,
        DIALOG
            | DIALOG_LIKE
            | FACTORY
            | REGISTRY_BUILDER
            | ENTRY_BUILDER
            | BASE
            | BASE_BUILDER
            | ACTION_BUTTON
            | ACTION_BUTTON_BUILDER
            | ACTION
            | CUSTOM_CLICK_ACTION
            | COMMAND_TEMPLATE_ACTION
            | STATIC_ACTION
            | BODY
            | PLAIN_BODY
            | ITEM_BODY
            | ITEM_BODY_BUILDER
            | INPUT
            | TEXT_INPUT
            | TEXT_INPUT_BUILDER
            | TEXT_MULTILINE
            | BOOL_INPUT
            | BOOL_INPUT_BUILDER
            | RANGE_INPUT
            | RANGE_INPUT_BUILDER
            | OPTION_INPUT
            | OPTION_INPUT_BUILDER
            | OPTION_ENTRY
            | DIALOG_TYPE
            | MULTI_ACTION
            | MULTI_ACTION_BUILDER
            | NOTICE
            | CONFIRMATION
            | DIALOG_LIST
            | DIALOG_LIST_BUILDER
            | SERVER_LINKS
            | SERVER_LINKS_BUILDER
            | BINARY_TAG_HOLDER
            | RESPONSE_VIEW
            | COMMON_CONN
            | GAME_CONN
            | CUSTOM_CLICK_EVENT
            | OPTIONS
            | OPTIONS_BUILDER
    )
}

pub(super) fn assignable(name: &str, target: &str) -> bool {
    match target {
        DIALOG_LIKE => name == DIALOG,
        REGISTRY_BUILDER => name == ENTRY_BUILDER,
        ACTION => matches!(name, CUSTOM_CLICK_ACTION | COMMAND_TEMPLATE_ACTION | STATIC_ACTION),
        BODY => matches!(name, PLAIN_BODY | ITEM_BODY),
        INPUT => matches!(name, TEXT_INPUT | BOOL_INPUT | RANGE_INPUT | OPTION_INPUT),
        DIALOG_TYPE => matches!(name, MULTI_ACTION | NOTICE | CONFIRMATION | DIALOG_LIST | SERVER_LINKS),
        COMMON_CONN => matches!(name, GAME_CONN | CONFIGURATION),
        _ => false,
    }
}

impl Plugins {
    pub fn custom_click(&mut self, server: &mut dyn Server, id: u128, key: &str, payload: Option<&Tag>) {
        if key == CALLBACK_KEY {
            let Some(Tag::Compound(data)) = payload else { return };
            let (Some(callback), Some(owner)) = (data.string("id"), data.get("plugin").and_then(Tag::int_value)) else { return };
            let Ok(owner) = usize::try_from(owner) else { return };
            if owner >= self.plugins.len() { return; }
            let tag = Tag::Compound(data.clone());
            self.attempt(Some(server), owner, "dialog callback", |exec| exec.run_click_callback(id, owner, callback, &tag));
            return;
        }
        if !self.listens(CUSTOM_CLICK_EVENT) {
            return;
        }
        self.event(server, CUSTOM_CLICK_EVENT, |exec, event| {
            let player = exec.sender(Sender::Player(id))?;
            let conn = exec.new_object(GAME_CONN)?;
            exec.put(conn, "player", player)?;
            let key = exec.key(key)?;
            let view = if let Some(tag) = payload {
                let view = exec.new_object(RESPONSE_VIEW)?;
                let nbt = exec.native_tag(tag)?;
                exec.put(view, "tag", nbt)?;
                view
            } else {
                Value::Null
            };
            exec.put(event, "connection", conn)?;
            exec.put(event, "key", key)?;
            exec.put(event, "view", view)?;
            exec.fire(event)
        });
    }
}

impl Execution<'_> {
    fn run_click_callback(&mut self, player: u128, owner: usize, id: &str, tag: &Tag) -> Result<()> {
        let table = self.named(CALLBACKS, "server")?;
        let Ok(entries) = self.pairs(table) else { return Ok(()) };
        let Some(&(key, entry)) = entries.iter().find(|(k, _)| self.text(*k).ok() == Some(id)) else { return Ok(()) };
        if self.field(entry, "owner") != Value::Int(owner as i32) { return Ok(()); }
        let now = self.invoke(Member::new("java/lang/System", "currentTimeMillis", "()J"), None, &[], true)?.long()?;
        let uses = self.field(entry, "uses").int()?;
        if now > self.field(entry, "expires").long()? || uses == 0 {
            self.pairs_mut(table)?.retain(|(k, _)| *k != key);
            return Ok(());
        }
        if uses > 0 {
            self.put(entry, "uses", Value::Int(uses - 1))?;
            if uses == 1 { self.pairs_mut(table)?.retain(|(k, _)| *k != key); }
        }
        let view = self.new_object(RESPONSE_VIEW)?;
        let nbt = self.native_tag(tag)?;
        self.put(view, "tag", nbt)?;
        let audience = self.sender(Sender::Player(player))?;
        let callback = self.field(entry, "callback");
        self.virtual_call(callback, "accept", "(Lio/papermc/paper/dialog/DialogResponseView;Lnet/kyori/adventure/audience/Audience;)V", &[view, audience])?;
        Ok(())
    }

    fn click_callback_action(&mut self, callback: Value, options: Value) -> Result<Value> {
        let (uses, lifetime) = if options == Value::Null { (Value::Int(1), Value::Null) }
            else { (self.field(options, "uses"), self.field(options, "lifetime")) };
        let lifetime = if lifetime == Value::Null { 12 * 60 * 60 * 1000 }
            else { self.virtual_call(lifetime, "toMillis", "()J", &[])?.long()? };
        let now = self.invoke(Member::new("java/lang/System", "currentTimeMillis", "()J"), None, &[], true)?.long()?;
        let uuid = self.invoke(Member::new("java/util/UUID", "randomUUID", "()Ljava/util/UUID;"), None, &[], true)?;
        let uuid = self.virtual_call(uuid, "toString", "()Ljava/lang/String;", &[])?;
        let entry = self.new_object(CALLBACKS)?;
        self.put(entry, "callback", callback)?;
        self.put(entry, "uses", uses)?;
        self.put(entry, "expires", Value::Long(now.saturating_add(lifetime)))?;
        self.put(entry, "owner", Value::Int(self.owner as i32))?;
        let table = self.named(CALLBACKS, "server")?;
        if self.pairs(table).is_err() { self.object_mut(table)?.data = Data::Map(Vec::new()); }
        self.map_put(table, uuid, entry)?;
        let action = self.new_object(CUSTOM_CLICK_ACTION)?;
        let key = self.key(CALLBACK_KEY)?;
        self.put(action, "id", key)?;
        let additions = self.string(format!("{{id:\"{}\",plugin:{}}}", self.text(uuid)?, self.owner))?;
        self.put(action, "additions", additions)?;
        Ok(action)
    }

    fn tag_entry(&self, view: Value, key: &str) -> Option<Value> {
        let tag = self.field(view, "tag");
        let Data::Map(entries) = &self.object(tag).ok()?.data else {
            return None;
        };
        entries.iter().find(|(k, _)| self.text(*k).ok() == Some(key)).map(|(_, v)| *v)
    }

    fn build_dialog(&mut self, builder: Value) -> Result<Value> {
        let dialog = self.new_object(DIALOG)?;
        self.put(dialog, "base", self.field(builder, "base"))?;
        self.put(dialog, "type", self.field(builder, "type"))?;
        Ok(dialog)
    }

    pub(super) fn dialog_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        use Value::{Int, Null};
        let first = || arg(args, 0);
        let result = match (m.class, m.name) {
            (BINARY_TAG_HOLDER, "binaryTagHolder" | "of") => {
                let text = self.text(first()?)?.to_owned();
                self.allocate(BINARY_TAG_HOLDER, Data::Text(text))?
            }
            (BINARY_TAG_HOLDER, "string") => self.string(self.text(this)?.to_owned())?,
            (DIALOG, "create") => {
                let factory = self.new_object(FACTORY)?;
                let builder = self.new_object(ENTRY_BUILDER)?;
                self.put(factory, "builder", builder)?;
                self.virtual_call(first()?, "accept", "(Ljava/lang/Object;)V", &[factory])?;
                self.build_dialog(builder)?
            }
            (FACTORY, "empty") => {
                let builder = self.field(this, "builder");
                if builder != Null {
                    builder
                } else {
                    let builder = self.new_object(ENTRY_BUILDER)?;
                    self.put(this, "builder", builder)?;
                    builder
                }
            }
            (ENTRY_BUILDER, "base" | "type") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (ENTRY_BUILDER, "build") => self.build_dialog(this)?,
            (BASE, "builder") => {
                let builder = self.new_object(BASE_BUILDER)?;
                self.put(builder, "title", first()?)?;
                self.put(builder, "canCloseWithEscape", true.into())?;
                builder
            }
            (BASE_BUILDER, "title" | "externalTitle" | "canCloseWithEscape" | "pause" | "afterAction" | "body" | "inputs") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (BASE_BUILDER, "build") => self.copy_object(this, BASE)?,
            (BASE, "title" | "externalTitle" | "canCloseWithEscape" | "pause" | "afterAction" | "body" | "inputs") => {
                self.field(this, m.name)
            }
            (ACTION_BUTTON, "builder") => {
                let builder = self.new_object(ACTION_BUTTON_BUILDER)?;
                self.put(builder, "label", first()?)?;
                self.put(builder, "width", Int(150))?;
                builder
            }
            (ACTION_BUTTON, "create") => {
                let button = self.new_object(ACTION_BUTTON)?;
                self.put(button, "label", first()?)?;
                self.put(button, "tooltip", arg(args, 1)?)?;
                self.put(button, "width", arg(args, 2)?)?;
                self.put(button, "action", arg(args, 3)?)?;
                button
            }
            (ACTION_BUTTON_BUILDER, "tooltip" | "width" | "action") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (ACTION_BUTTON_BUILDER, "build") => self.copy_object(this, ACTION_BUTTON)?,
            (ACTION_BUTTON, "label" | "tooltip" | "width" | "action") => self.field(this, m.name),
            (ACTION, "customClick") if m.descriptor.starts_with("(Lio/papermc/paper/registry/data/dialog/action/DialogActionCallback;") =>
                self.click_callback_action(first()?, args.get(1).copied().unwrap_or(Null))?,
            (OPTIONS, "builder") => {
                let builder = self.new_object(OPTIONS_BUILDER)?;
                let source = args.first().copied().unwrap_or(Null);
                self.put(builder, "uses", if source == Null { Int(1) } else { self.field(source, "uses") })?;
                self.put(builder, "lifetime", if source == Null { Null } else { self.field(source, "lifetime") })?;
                builder
            }
            (OPTIONS_BUILDER, "uses" | "lifetime") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (OPTIONS_BUILDER, "build") => self.copy_object(this, OPTIONS)?,
            (OPTIONS, "uses") => self.field(this, "uses"),
            (OPTIONS, "lifetime") => match self.field(this, "lifetime") {
                Null => self.invoke(Member::new("java/time/Duration", "ofHours", "(J)Ljava/time/Duration;"), None, &[Value::Long(12)], true)?,
                lifetime => lifetime,
            },
            (ACTION, "customClick") => {
                let action = self.new_object(CUSTOM_CLICK_ACTION)?;
                self.put(action, "id", first()?)?;
                self.put(action, "additions", args.get(1).copied().unwrap_or(Null))?;
                action
            }
            (ACTION, "commandTemplate") => {
                let action = self.new_object(COMMAND_TEMPLATE_ACTION)?;
                self.put(action, "template", first()?)?;
                action
            }
            (ACTION, "staticAction") => {
                let action = self.new_object(STATIC_ACTION)?;
                self.put(action, "value", first()?)?;
                action
            }
            (CUSTOM_CLICK_ACTION, "id" | "additions")
            | (COMMAND_TEMPLATE_ACTION, "template")
            | (STATIC_ACTION, "value") => self.field(this, m.name),
            (BODY, "plainMessage") => {
                let body = self.new_object(PLAIN_BODY)?;
                self.put(body, "contents", first()?)?;
                self.put(body, "width", args.get(1).copied().unwrap_or(Int(200)))?;
                body
            }
            (PLAIN_BODY, "contents" | "width") => self.field(this, m.name),
            (BODY, "item") => {
                let builder = self.new_object(ITEM_BODY_BUILDER)?;
                self.put(builder, "item", first()?)?;
                self.put(builder, "showDecorations", true.into())?;
                self.put(builder, "showTooltip", true.into())?;
                self.put(builder, "width", Int(16))?;
                self.put(builder, "height", Int(16))?;
                builder
            }
            (ITEM_BODY_BUILDER, "description" | "showDecorations" | "showTooltip" | "width" | "height") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (ITEM_BODY_BUILDER, "build") => self.copy_object(this, ITEM_BODY)?,
            (ITEM_BODY, "item" | "description" | "showDecorations" | "showTooltip" | "width" | "height") => self.field(this, m.name),
            (INPUT, "text") if args.len() == 2 => {
                let builder = self.new_object(TEXT_INPUT_BUILDER)?;
                self.put(builder, "key", first()?)?;
                self.put(builder, "label", arg(args, 1)?)?;
                self.put(builder, "width", Int(200))?;
                self.put(builder, "labelVisible", true.into())?;
                let empty = self.string("")?;
                self.put(builder, "initial", empty)?;
                self.put(builder, "maxLength", Int(32))?;
                builder
            }
            (INPUT, "text") => {
                let input = self.new_object(TEXT_INPUT)?;
                for (i, key) in ["key", "width", "label", "labelVisible", "initial", "maxLength", "multiline"]
                    .into_iter()
                    .enumerate()
                {
                    if let Some(&val) = args.get(i) {
                        self.put(input, key, val)?;
                    }
                }
                input
            }
            (TEXT_INPUT_BUILDER, "width" | "labelVisible" | "initial" | "maxLength" | "multiline") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (TEXT_INPUT_BUILDER, "build") => self.copy_object(this, TEXT_INPUT)?,
            (TEXT_MULTILINE, "create") => {
                let opts = self.new_object(TEXT_MULTILINE)?;
                self.put(opts, "maxLines", first()?)?;
                self.put(opts, "height", arg(args, 1)?)?;
                opts
            }
            (TEXT_INPUT, "width" | "labelVisible" | "initial" | "maxLength" | "multiline" | "key" | "label") => {
                self.field(this, m.name)
            }
            (INPUT, "bool") => {
                let builder = self.new_object(BOOL_INPUT_BUILDER)?;
                self.put(builder, "key", first()?)?;
                self.put(builder, "label", arg(args, 1)?)?;
                self.put(builder, "initial", false.into())?;
                let t = self.string("true")?;
                let f = self.string("false")?;
                self.put(builder, "onTrue", t)?;
                self.put(builder, "onFalse", f)?;
                builder
            }
            (BOOL_INPUT_BUILDER, "initial" | "onTrue" | "onFalse") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (BOOL_INPUT_BUILDER, "build") => self.copy_object(this, BOOL_INPUT)?,
            (INPUT, "numberRange") => {
                let builder = self.new_object(RANGE_INPUT_BUILDER)?;
                self.put(builder, "key", first()?)?;
                self.put(builder, "label", arg(args, 1)?)?;
                self.put(builder, "start", arg(args, 2)?)?;
                self.put(builder, "end", arg(args, 3)?)?;
                self.put(builder, "width", Int(200))?;
                let format = self.string("options.generic_value")?;
                self.put(builder, "labelFormat", format)?;
                builder
            }
            (RANGE_INPUT_BUILDER, "width" | "labelFormat" | "initial" | "step") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (RANGE_INPUT_BUILDER, "build") => self.copy_object(this, RANGE_INPUT)?,
            (INPUT, "singleOption") => {
                let builder = self.new_object(OPTION_INPUT_BUILDER)?;
                self.put(builder, "key", first()?)?;
                self.put(builder, "label", arg(args, 1)?)?;
                self.put(builder, "options", arg(args, 2)?)?;
                self.put(builder, "width", Int(200))?;
                self.put(builder, "labelVisible", true.into())?;
                builder
            }
            (OPTION_INPUT_BUILDER, "width" | "labelVisible") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (OPTION_INPUT_BUILDER, "build") => self.copy_object(this, OPTION_INPUT)?,
            (OPTION_ENTRY, "create") => {
                let entry = self.new_object(OPTION_ENTRY)?;
                self.put(entry, "id", first()?)?;
                self.put(entry, "display", arg(args, 1)?)?;
                self.put(entry, "initial", arg(args, 2)?)?;
                entry
            }
            (DIALOG_TYPE, "multiAction") if args.len() == 1 => {
                let builder = self.new_object(MULTI_ACTION_BUILDER)?;
                self.put(builder, "actions", first()?)?;
                self.put(builder, "columns", Int(2))?;
                builder
            }
            (DIALOG_TYPE, "multiAction") => {
                let ty = self.new_object(MULTI_ACTION)?;
                self.put(ty, "actions", first()?)?;
                self.put(ty, "exitAction", arg(args, 1)?)?;
                self.put(ty, "columns", arg(args, 2)?)?;
                ty
            }
            (MULTI_ACTION_BUILDER, "columns" | "exitAction") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (MULTI_ACTION_BUILDER, "build") => self.copy_object(this, MULTI_ACTION)?,
            (MULTI_ACTION, "actions" | "exitAction" | "columns") => self.field(this, m.name),
            (DIALOG_TYPE, "notice") => {
                let ty = self.new_object(NOTICE)?;
                if let Some(&action) = args.first() {
                    self.put(ty, "action", action)?;
                }
                ty
            }
            (NOTICE, "action") => self.field(this, "action"),
            (DIALOG_TYPE, "confirmation") => {
                let ty = self.new_object(CONFIRMATION)?;
                self.put(ty, "yesButton", first()?)?;
                self.put(ty, "noButton", arg(args, 1)?)?;
                ty
            }
            (CONFIRMATION, "yesButton" | "noButton") => self.field(this, m.name),
            (DIALOG_TYPE, "dialogList") => {
                let builder = self.new_object(DIALOG_LIST_BUILDER)?;
                self.put(builder, "dialogs", first()?)?;
                self.put(builder, "columns", Int(2))?;
                self.put(builder, "buttonWidth", Int(150))?;
                builder
            }
            (DIALOG_LIST_BUILDER, "exitAction" | "columns" | "buttonWidth") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (DIALOG_LIST_BUILDER, "build") => self.copy_object(this, DIALOG_LIST)?,
            (DIALOG_TYPE, "serverLinks") => {
                let builder = self.new_object(SERVER_LINKS_BUILDER)?;
                self.put(builder, "columns", Int(2))?;
                self.put(builder, "buttonWidth", Int(150))?;
                builder
            }
            (SERVER_LINKS_BUILDER, "exitAction" | "columns" | "buttonWidth") => {
                self.put(this, m.name, first()?)?;
                this
            }
            (SERVER_LINKS_BUILDER, "build") => self.copy_object(this, SERVER_LINKS)?,
            (CUSTOM_CLICK_EVENT, "getIdentifier") => self.field(this, "key"),
            (CUSTOM_CLICK_EVENT, "getCommonConnection") => self.field(this, "connection"),
            (CUSTOM_CLICK_EVENT, "getDialogResponseView") => self.field(this, "view"),
            (RESPONSE_VIEW, "getText" | "getBoolean" | "getFloat") => {
                let key = self.text(first()?)?.to_owned();
                let Some(entry) = self.tag_entry(this, &key) else {
                    return Ok(Some(Null));
                };
                let raw = self.field(entry, "value");
                match m.name {
                    "getText" => match self.text(if raw != Null { raw } else { entry }).ok().map(str::to_owned) {
                        Some(text) => self.string(text)?,
                        None => Null,
                    },
                    "getBoolean" => self.boxed("java/lang/Boolean", raw.int().is_ok_and(|n| n != 0).into())?,
                    _ => self.boxed("java/lang/Float", Value::Float(raw.float().unwrap_or(0.0)))?,
                }
            }
            (RESPONSE_VIEW, "payload") => {
                let tag = self.field(this, "tag");
                if tag == Null {
                    Null
                } else {
                    let snbt = self.virtual_call(tag, "toString", "()Ljava/lang/String;", &[])?;
                    let text = self.text(snbt)?.to_owned();
                    self.allocate(BINARY_TAG_HOLDER, Data::Text(text))?
                }
            }
            (GAME_CONN | COMMON_CONN, "getPlayer") if self.vm.heap.class(this)? == GAME_CONN => {
                self.field(this, "player")
            }
            (GAME_CONN | COMMON_CONN | CONFIGURATION, "getAudience") => {
                if self.vm.heap.class(this)? == GAME_CONN {
                    self.field(this, "player")
                } else {
                    let empty = self.new_object(audience::AUDIENCE)?;
                    let mode = self.string("empty")?;
                    self.put(empty, "filter", mode)?;
                    empty
                }
            }
            (GAME_CONN, "getProfile") => {
                self.virtual_call(self.field(this, "player"), "getPlayerProfile", "()Lcom/destroystokyo/paper/profile/PlayerProfile;", &[])?
            }
            (GAME_CONN, "isConnected") => {
                self.virtual_call(self.field(this, "player"), "isConnected", "()Z", &[])?
            }
            (CONFIGURATION, "isConnected") => true.into(),
            (CONFIGURATION, "getClientAddress") => self.field(this, "address"),
            (GAME_CONN, "getClientAddress") => {
                self.virtual_call(self.field(this, "player"), "getAddress", "()Ljava/net/InetSocketAddress;", &[])?
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    pub(super) fn dialog_to_nbt(&mut self, value: Value) -> Result<Tag> {
        let base = self.field(value, "base");
        let kind = self.field(value, "type");
        if base == Value::Null || kind == Value::Null {
            return Err(Fault::new("java/lang/IllegalArgumentException", "incomplete dialog"));
        }
        let mut root = Compound::new();
        let title = self.field(base, "title");
        if title == Value::Null {
            return Err(Fault::new("java/lang/IllegalArgumentException", "dialog missing title"));
        }
        let title = crate::message_tag(&self.message(title)?);
        root.insert("title".into(), title);
        let ext = self.field(base, "externalTitle");
        if ext != Value::Null {
            let ext = crate::message_tag(&self.message(ext)?);
            root.insert("external_title".into(), ext);
        }
        let escape = self.field(base, "canCloseWithEscape");
        root.insert("can_close_with_escape".into(), Tag::Byte(i8::from(escape == Value::Null || escape.truth())));
        let after = self.field(base, "afterAction");
        let after_name = if after == Value::Null {
            "close".to_owned()
        } else {
            self.text(after)?.to_ascii_lowercase()
        };
        let pause_val = self.field(base, "pause");
        let pause = if pause_val != Value::Null {
            pause_val.truth()
        } else {
            after_name != "none"
        };
        root.insert("pause".into(), Tag::Byte(i8::from(pause)));
        root.insert("after_action".into(), Tag::String(after_name));
        let bodies = self.field(base, "body");
        if bodies != Value::Null {
            let mut list = Vec::new();
            for item in self.iterable_items(bodies)? {
                if let Some(tag) = self.serialize_body(item)? {
                    list.push(tag);
                }
            }
            if !list.is_empty() {
                root.insert("body".into(), Tag::List(list));
            }
        }
        let inputs = self.field(base, "inputs");
        if inputs != Value::Null {
            let mut list = Vec::new();
            for item in self.iterable_items(inputs)? {
                if let Some(tag) = self.serialize_input(item)? {
                    list.push(tag);
                }
            }
            if !list.is_empty() {
                root.insert("inputs".into(), Tag::List(list));
            }
        }
        let type_class = self.vm.heap.class(kind)?.to_owned();
        match type_class.as_str() {
            MULTI_ACTION => {
                root.insert("type".into(), Tag::String("minecraft:multi_action".into()));
                let mut actions = Vec::new();
                let items = self.field(kind, "actions");
                if items != Value::Null {
                    for btn in self.iterable_items(items)? {
                        actions.push(self.serialize_action_button(btn)?);
                    }
                }
                root.insert("actions".into(), Tag::List(actions));
                let exit = self.field(kind, "exitAction");
                if exit != Value::Null {
                    root.insert("exit_action".into(), self.serialize_action_button(exit)?);
                }
                let cols = self.field(kind, "columns").int().unwrap_or(2).max(1);
                root.insert("columns".into(), Tag::Int(cols));
            }
            NOTICE => {
                root.insert("type".into(), Tag::String("minecraft:notice".into()));
                let action = self.field(kind, "action");
                if action != Value::Null {
                    root.insert("action".into(), self.serialize_action_button(action)?);
                }
            }
            CONFIRMATION => {
                root.insert("type".into(), Tag::String("minecraft:confirmation".into()));
                let yes = self.field(kind, "yesButton");
                let no = self.field(kind, "noButton");
                root.insert("yes".into(), self.serialize_action_button(yes)?);
                root.insert("no".into(), self.serialize_action_button(no)?);
            }
            SERVER_LINKS => {
                root.insert("type".into(), Tag::String("minecraft:server_links".into()));
                let exit = self.field(kind, "exitAction");
                if exit != Value::Null {
                    root.insert("exit_action".into(), self.serialize_action_button(exit)?);
                }
                root.insert("columns".into(), Tag::Int(self.field(kind, "columns").int().unwrap_or(2).max(1)));
                root.insert("button_width".into(), Tag::Int(self.field(kind, "buttonWidth").int().unwrap_or(150)));
            }
            _ => {
                return Err(Fault::new("java/lang/IllegalArgumentException", format!("unsupported dialog type {type_class}")));
            }
        }
        Ok(Tag::Compound(root))
    }

    fn serialize_body(&mut self, value: Value) -> Result<Option<Tag>> {
        if value == Value::Null {
            return Ok(None);
        }
        let class = self.vm.heap.class(value)?.to_owned();
        if class != PLAIN_BODY {
            return Ok(None);
        }
        let contents = crate::message_tag(&self.message(self.field(value, "contents"))?);
        let width = self.field(value, "width").int().unwrap_or(200);
        let mut map = Compound::new();
        map.insert("type".into(), Tag::String("minecraft:plain_message".into()));
        map.insert("contents".into(), contents);
        map.insert("width".into(), Tag::Int(width));
        Ok(Some(Tag::Compound(map)))
    }

    fn serialize_input(&mut self, value: Value) -> Result<Option<Tag>> {
        if value == Value::Null {
            return Ok(None);
        }
        let class = self.vm.heap.class(value)?.to_owned();
        let mut map = Compound::new();
        let key = self.text(self.field(value, "key"))?.to_owned();
        map.insert("key".into(), Tag::String(key));
        let label = crate::message_tag(&self.message(self.field(value, "label"))?);
        map.insert("label".into(), label);
        match class.as_str() {
            TEXT_INPUT => {
                map.insert("type".into(), Tag::String("minecraft:text".into()));
                map.insert("width".into(), Tag::Int(self.field(value, "width").int().unwrap_or(200)));
                let visible = self.field(value, "labelVisible");
                map.insert("label_visible".into(), Tag::Byte(i8::from(visible == Value::Null || visible.truth())));
                let initial = self.field(value, "initial");
                if initial != Value::Null {
                    map.insert("initial".into(), Tag::String(self.text(initial)?.to_owned()));
                }
                map.insert("max_length".into(), Tag::Int(self.field(value, "maxLength").int().unwrap_or(32).max(1)));
                let multi = self.field(value, "multiline");
                if multi != Value::Null {
                    let mut m = Compound::new();
                    let lines = self.field(multi, "maxLines");
                    if lines != Value::Null {
                        m.insert("max_lines".into(), Tag::Int(self.field(lines, "value").int().unwrap_or(1)));
                    }
                    let height = self.field(multi, "height");
                    if height != Value::Null {
                        m.insert("height".into(), Tag::Int(self.field(height, "value").int().unwrap_or(32)));
                    }
                    map.insert("multiline".into(), Tag::Compound(m));
                }
            }
            BOOL_INPUT => {
                map.insert("type".into(), Tag::String("minecraft:boolean".into()));
                map.insert("initial".into(), Tag::Byte(i8::from(self.field(value, "initial").truth())));
                map.insert("on_true".into(), Tag::String(self.text(self.field(value, "onTrue"))?.to_owned()));
                map.insert("on_false".into(), Tag::String(self.text(self.field(value, "onFalse"))?.to_owned()));
            }
            RANGE_INPUT => {
                map.insert("type".into(), Tag::String("minecraft:number_range".into()));
                map.insert("width".into(), Tag::Int(self.field(value, "width").int().unwrap_or(200)));
                map.insert("label_format".into(), Tag::String(self.text(self.field(value, "labelFormat"))?.to_owned()));
                map.insert("start".into(), Tag::Float(self.field(value, "start").float().unwrap_or(0.0)));
                map.insert("end".into(), Tag::Float(self.field(value, "end").float().unwrap_or(1.0)));
                let initial = self.field(value, "initial");
                if initial != Value::Null {
                    map.insert("initial".into(), Tag::Float(self.field(initial, "value").float().unwrap_or(0.0)));
                }
                let step = self.field(value, "step");
                if step != Value::Null {
                    map.insert("step".into(), Tag::Float(self.field(step, "value").float().unwrap_or(1.0)));
                }
            }
            OPTION_INPUT => {
                map.insert("type".into(), Tag::String("minecraft:single_option".into()));
                map.insert("width".into(), Tag::Int(self.field(value, "width").int().unwrap_or(200)));
                let visible = self.field(value, "labelVisible");
                map.insert("label_visible".into(), Tag::Byte(i8::from(visible == Value::Null || visible.truth())));
                let mut opts = Vec::new();
                let list = self.field(value, "options");
                if list != Value::Null {
                    for opt in self.iterable_items(list)? {
                        let mut om = Compound::new();
                        om.insert("id".into(), Tag::String(self.text(self.field(opt, "id"))?.to_owned()));
                        let display = self.field(opt, "display");
                        if display != Value::Null {
                            om.insert("display".into(), crate::message_tag(&self.message(display)?));
                        }
                        om.insert("initial".into(), Tag::Byte(i8::from(self.field(opt, "initial").truth())));
                        opts.push(Tag::Compound(om));
                    }
                }
                map.insert("options".into(), Tag::List(opts));
            }
            _ => return Ok(None),
        }
        Ok(Some(Tag::Compound(map)))
    }

    fn serialize_action_button(&mut self, value: Value) -> Result<Tag> {
        let mut map = Compound::new();
        let label = crate::message_tag(&self.message(self.field(value, "label"))?);
        map.insert("label".into(), label);
        let tooltip = self.field(value, "tooltip");
        if tooltip != Value::Null {
            map.insert("tooltip".into(), crate::message_tag(&self.message(tooltip)?));
        }
        let width = self.field(value, "width").int().unwrap_or(150);
        map.insert("width".into(), Tag::Int(width));
        let action = self.field(value, "action");
        if action != Value::Null {
            map.insert("action".into(), self.serialize_dialog_action(action)?);
        }
        Ok(Tag::Compound(map))
    }

    fn serialize_dialog_action(&mut self, value: Value) -> Result<Tag> {
        let class = self.vm.heap.class(value)?.to_owned();
        let mut map = Compound::new();
        match class.as_str() {
            COMMAND_TEMPLATE_ACTION => {
                map.insert("type".into(), Tag::String("minecraft:dynamic/run_command".into()));
                let template = self.text(self.field(value, "template"))?.to_owned();
                map.insert("template".into(), Tag::String(template));
            }
            CUSTOM_CLICK_ACTION => {
                map.insert("type".into(), Tag::String("minecraft:dynamic/custom".into()));
                let id = self.text(self.field(value, "id"))?.to_owned();
                map.insert("id".into(), Tag::String(id));
                let additions = self.field(value, "additions");
                if additions != Value::Null {
                    let raw = self.text(additions)?.to_owned();
                    let tag = calcite_snbt::parse_snbt(&raw).unwrap_or(Tag::String(raw));
                    map.insert("additions".into(), tag);
                }
            }
            STATIC_ACTION => {
                let click = self.field(value, "value");
                let action = self.text(click)?.to_owned();
                let input = self.text(self.field(click, "input"))?.to_owned();
                map.insert("type".into(), Tag::String(format!("minecraft:{action}")));
                match action.as_str() {
                    "open_url" => {
                        map.insert("url".into(), Tag::String(input));
                    }
                    "run_command" | "suggest_command" => {
                        map.insert("command".into(), Tag::String(input));
                    }
                    "change_page" => {
                        map.insert("page".into(), Tag::Int(input.parse().unwrap_or(1)));
                    }
                    _ => {
                        map.insert("value".into(), Tag::String(input));
                    }
                }
            }
            _ => {
                return Err(Fault::new("java/lang/IllegalArgumentException", format!("unsupported dialog action {class}")));
            }
        }
        Ok(Tag::Compound(map))
    }
}
