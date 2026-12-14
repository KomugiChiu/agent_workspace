slint::slint! {
    #[edition = "1.19"]
    import { ListView, ScrollView, ComboBox, Palette } from "std-widgets.slint";
    export struct Entry { title: string, group: bool, nested: bool, expanded: bool, active: bool, id: int }
    export struct Message { body: string, mine: bool }
    export struct Block { styled: styled-text, lang: string, size: int }
    global Theme {
        in-out property <string> family: "Noto Sans CJK TC";
        in-out property <string> mono: "Noto Sans Mono CJK TC";
        in-out property <bool> dark;
        out property <color> ink: dark ? #ecece6 : #31312f;
        out property <color> muted: dark ? #acaea9 : #706f68;
        out property <color> line: dark ? #40413f : #deddd6;
        out property <color> surface: dark ? #252625 : #fffefa;
        out property <color> raised: dark ? #333432 : #f1efea;
        out property <color> sidebar: dark ? #1c1d1c : #f5f4ef;
        out property <color> accent: dark ? #f5a688 : #983c24;
    }
    export struct TermCell { text:string, row:int, col:int, span:int, fg:color, bg:color, bold:bool, italic:bool, underline:bool }
    export struct TermTab { title:string, id:int, active:bool }
    component TerminalView inherits Rectangle {
        in property <[TermCell]> cells;
        in property <bool> cursor-visible;
        in property <int> cursor-row;
        in property <int> cursor-col;
        in property <string> snapshot;
        in property <string> status;
        in property <string> mono;
        in property <bool> connected;
        in-out property <bool> selecting;
        private property <string> selection-text;
        changed selecting=>{if self.selecting {self.selection-text=self.snapshot;}}
        in property <[TermTab]> tabs;
        callback choose(int);
        callback close(int);
        callback reopen();
        callback typed(string,bool);
        callback key(string,bool,bool,bool);
        callback scroll(int);
        callback geometry(int,int);
        background: #181918;
        clip: true;
        private property <string> input;
        private property <bool> pasting;
        property <length> cw: metric.preferred-width;
        property <length> ch: metric.preferred-height + 2px;
        property <int> columns: max(20, floor((self.width - 20px) / cw));
        property <int> lines: max(6, floor((self.height - 83px) / ch));
        changed columns=>{root.geometry(root.lines,root.columns);}
        changed lines=>{root.geometry(root.lines,root.columns);}
        metric := Text { visible: false; font-family: root.mono; font-size: 14px; text:"M"; }
        Flickable {
            x: 8px; y: 5px; height: 29px; width:parent.width - 16px;
            content-width:max(self.width,root.tabs.length * 151px);
            content-height:self.height;
            HorizontalLayout {
                x:0; y:0; height:29px; width:root.tabs.length * 151px; spacing:6px;
            for tab in root.tabs: Rectangle {
                width: 145px; border-radius: 5px; background: tab.active ? #42453f : #292c28;
                Text { x: 8px; width: 108px; color: #e4e6de; text: tab.title; overflow: elide; vertical-alignment: center; font-size: 12px; }
                TouchArea { width: parent.width - 23px; clicked=>{root.selecting=false;root.choose(tab.id);entry.focus();} }
                Rectangle { x: parent.width - 23px; width: 23px;
                    Text { text:"×"; color:#c8c9c4; horizontal-alignment:center; vertical-alignment:center; }
                    TouchArea { clicked=>{root.close(tab.id);} }
                }
            }
        }
        }
        Text { x: 10px; y: 37px; height: 24px; width: parent.width - 256px; color:#b1b7a9; font-size: 12px; text:root.status; overflow:elide; vertical-alignment:center; }
        HorizontalLayout { x: parent.width - 244px; y: 36px; height: 26px; spacing: 5px;
            Rectangle { width: 71px; background:#30342d; border-radius:4px;
                Text { text:root.selecting ? "返回輸入" : "選取／複製"; color:#e0e4db; vertical-alignment:center; horizontal-alignment:center; font-size:11px; }
                TouchArea { clicked=>{root.selecting=!root.selecting;if root.selecting {copy.focus();} else {entry.focus();}} }
            }
            Rectangle { width: 65px; background:#30342d; border-radius:4px;
                Text { text:"回到最新"; color:#e0e4db; vertical-alignment:center; horizontal-alignment:center; font-size:11px; }
                TouchArea { clicked=>{root.scroll(-2147483647);root.selecting=false;entry.focus();} }
            }
            Rectangle { width: 85px; background:#30342d; border-radius:4px;
                Text { text:root.connected ? "終端執行中" : "重新開啟"; color:#e0e4db; vertical-alignment:center; horizontal-alignment:center; font-size:11px; }
                TouchArea { enabled:!root.connected; clicked=>{root.reopen();entry.focus();} }
            }
        }
        grid := Rectangle {
            x: 10px; y: 69px; width: parent.width - 20px; height: parent.height - 78px; clip:true;
            if !root.selecting: Rectangle {
                for cell in root.cells: Rectangle {
                    x: cell.col * root.cw; y: cell.row * root.ch; width: cell.span * root.cw; height: root.ch;
                    background: cell.bg;
                    Text { text:cell.text; color:cell.fg; font-family:root.mono; font-size:14px; font-weight:cell.bold ? 700 : 400; font-italic:cell.italic; vertical-alignment:center; }
                    if cell.underline: Rectangle { y: parent.height - 2px; height:1px; background:cell.fg; }
                }
                if root.cursor-visible: Rectangle { x:root.cursor-col * root.cw; y:root.cursor-row * root.ch; width:root.cw; height:root.ch; border-width:1px; border-color:#dedfd7; background:transparent; }
            }
            entry := TextInput {
                // A real text input handles IME composition and clipboard. Committed
                // text is forwarded to PTY; escape keys bypass the editor.
                x: min(root.cursor-col * root.cw,parent.width - root.cw);
                y: min(root.cursor-row * root.ch,parent.height - root.ch);
                width: max(root.cw,parent.width - self.x); height: root.ch; color:transparent;
                selection-background-color:transparent; font-family:root.mono;
                enabled: !root.selecting && root.connected;
                text <=> root.input; single-line:false;
                edited=>{
                    if root.input != "" {root.typed(root.input,root.pasting);root.input="";root.pasting=false;}
                }
                key-pressed(e)=>{
                    if root.selecting {return reject;}
                    if (e.modifiers.control && (e.text=="V" || e.text=="v")) {
                        root.pasting=true;self.paste();return accept;
                    }
                    if e.modifiers.control && e.modifiers.shift && (e.text=="C" || e.text=="c") {
                        root.selecting=true;copy.focus();return accept;
                    }
                    if e.text==Key.Return {root.key("Enter",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.Backspace {root.key("Backspace",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.Escape {root.key("Escape",false,false,false);return accept;}
                    if e.text==Key.Tab {root.key("Tab",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.UpArrow {root.key("Up",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.DownArrow {root.key("Down",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.LeftArrow {root.key("Left",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.RightArrow {root.key("Right",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.Home {root.key("Home",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.End {root.key("End",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.Delete {root.key("Delete",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.PageUp {root.key("PageUp",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.PageDown {root.key("PageDown",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.F1 {root.key("F1",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.F2 {root.key("F2",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.F3 {root.key("F3",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.F4 {root.key("F4",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.F5 {root.key("F5",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.F6 {root.key("F6",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.F7 {root.key("F7",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.F8 {root.key("F8",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.F9 {root.key("F9",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.F10 {root.key("F10",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.F11 {root.key("F11",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.text==Key.F12 {root.key("F12",e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    if e.modifiers.control || e.modifiers.alt {root.key(e.text,e.modifiers.control,e.modifiers.alt,e.modifiers.shift);return accept;}
                    return reject;
                }
            }
            TouchArea {
                enabled:!root.selecting;
                mouse-cursor:text;
                clicked=>{entry.focus();}
                scroll-event(e)=>{if e.delta-y==0px {return reject;} root.scroll(e.delta-y>0px ? 3 : -3);return accept;}
            }
            copy := TextInput { visible:root.selecting; enabled:root.selecting; text:root.selection-text; read-only:true; single-line:false; wrap:no-wrap; color:#ededE8; font-family:root.mono; font-size:14px; vertical-alignment:top; selection-background-color:#7c4634; }
        }
        public function focus-terminal(){root.selecting=false;entry.focus();}
    }
    component Label inherits Text {
        color: Theme.ink;
        font-size: 15px;
        vertical-alignment: center;
    }

    component Section inherits Rectangle {
        in property <Block> block;
        property <bool> code: block.lang != "";
        property <bool> copied;
        background: code ? (Theme.dark ? #1c1d1c : #f7f7f5) : transparent;
        border-radius: 10px;
        border-width: code ? 1px : 0px; border-color: Theme.line;
        height: content.height + (code ? 58px : 0px);
        content := StyledText {
            x: root.code ? 16px : 0px; y: root.code ? 45px : 0px;
            width: parent.width - 2 * self.x; height: self.preferred-height;
            text: root.block.styled;
            default-font-family: root.code ? Theme.mono : Theme.family;
            default-font-size: root.block.size * 1px;
            default-color: root.code ? (Theme.dark ? #9cdcc7 : #246253) : Theme.ink;
            selectable: true; selection-background-color: #a54b32; selection-foreground-color: white;
        }
        if code: Rectangle {
            y: 0; height: 34px;
            Label { x: 16px; width: parent.width - 115px; overflow: elide; text: root.block.lang; color: Theme.muted; font-size: 13px; }
            Rectangle { y: 33px; height: 1px; background: Theme.line; }
            Rectangle {
                x: parent.width - 88px; width: 82px; height: 26px; border-radius: 5px;
                background: copy-hit.has-hover ? Theme.raised : transparent;
                Label { horizontal-alignment: center; text: root.copied ? "已複製" : "複製程式碼"; color: Theme.accent; font-size: 13px; }
                copy-hit := TouchArea {
                    mouse-cursor: pointer;
                    clicked => {
                        content.select-all(); content.copy(); content.clear-selection();
                        root.copied = true;
                    }
                }
            }
        }
        Timer { running: root.copied; interval: 1500ms; triggered => { root.copied = false; } }
    }
    component Mark inherits Rectangle {
        background: #c65032;
        border-radius: 8px;
        Path {
            x: parent.width * 0.22; y: parent.height * 0.22;
            width: parent.width * 0.56; height: parent.height * 0.56;
            stroke: white; stroke-width: 2px;
            commands: "M 2 0 V 18 M 16 0 L 2 11 M 7 7 L 17 18";
        }
    }

    component Bubble inherits Rectangle {
        in property <Message> msg;
        in property <[Block]> blocks;
        property <length> inset: max(20px, (self.width - 720px) / 2);
        property <length> available: self.width - 2 * inset;
        height: panel.height + 16px;
        if !msg.mine: Mark { x: root.inset; y: 3px; width: 29px; height: 29px; }
        panel := Rectangle {
            width: root.msg.mine ? min(root.available * 0.88, max(root.blocks.length > 1 || (root.blocks.length == 1 && root.blocks[0].lang != "") ? 265px : 74px, measure.preferred-width + 34px)) : root.available - 43px;
            x: root.msg.mine ? root.width - root.inset - self.width : root.inset + 43px;
            y: 0;
            height: stack.y + stack.height + (root.msg.mine ? 12px : 0px);
            background: root.msg.mine ? Theme.raised : transparent;
            border-radius: 16px;
            measure := Text { visible: false; text: root.msg.body; font-size: 16px; }
            if !root.msg.mine: Label { x: 0; text: "komugi assistant"; y: 3px; height: 24px; font-weight: 700; }
            stack := VerticalLayout {
                x: root.msg.mine ? 17px : 0px; y: root.msg.mine ? 12px : 37px;
                width: parent.width - 2 * self.x; height: self.preferred-height;
                spacing: 12px;
                for part in root.blocks: Section { block: part; }
            }
        }
    }

    export component App inherits Window {
        in-out property <string> ui-family <=> Theme.family;
        in-out property <string> code-family <=> Theme.mono;
        init => { Palette.color-scheme = Theme.dark ? ColorScheme.dark : ColorScheme.light; }
        changed dark => { Palette.color-scheme = Theme.dark ? ColorScheme.dark : ColorScheme.light; }
        in property <string> actual-model;
        in property <bool> terminal-mode;
        in property <[TermCell]> terminal-cells;
        in property <[TermTab]> terminal-tabs;
        in property <string> terminal-text;
        in property <string> terminal-status;
        in property <bool> terminal-connected;
        in property <bool> terminal-cursor-visible;
        in property <int> terminal-cursor-row;
        in property <int> terminal-cursor-col;
        callback terminal-write(string,bool);
        callback terminal-key(string,bool,bool,bool);
        callback terminal-resize(int,int);
        callback terminal-scroll(int);
        callback terminal-close(int);
        callback terminal-open();
        in-out property <int> terminal-rows: 30;
        in-out property <int> terminal-cols: 90;
        public function focus-terminal(){term.focus-terminal();}
        title: "komugi agent workspace";
        preferred-width: 1120px; preferred-height: 760px;
        min-width: 860px; min-height: 620px;
        background: Theme.surface;
        default-font-family: Theme.family;
        in property <[Entry]> entries;
        in property <[Message]> messages;
        in property <string> heading;
        in property <string> project;
        in-out property <string> draft;
        callback select(int);
        callback create(bool);
        callback send();
        callback hide-chat();
        callback hide-session(int);
        callback filter();
        in-out property <bool> show-hidden;
        in-out property <string> model-choice;
        in-out property <int> effort-index;
        in-out property <int> permission-index;
        callback cancel();
        callback answer(string,bool);
        callback changed(string);
        in property <string> permission-id;
        in property <string> tool;
        in property <string> args;
        in property <bool> watching;
        out property <bool> at-end: feed.content-height + feed.content-y <= feed.visible-height + 40px;
        callback pick();
        callback refresh();
        in property <bool> busy;
        in property <bool> demo;
        in property <bool> in-project;
        in property <string> location;
        in property <string> notice;
        pure callback render(string) -> [Block];
        in-out property <bool> dark <=> Theme.dark;
        in-out property <length> side-width: 253px;
        public function jump(i: int) { feed.ensure-row-visible(i, instant); }

        side := Rectangle { x: 0;
            width: min(side-width, root.width - 510px); background: Theme.sidebar;
            ContextMenuArea {
                Menu { MenuItem { title:"顯示／隱藏所有已隱藏對話"; activated=>{root.show-hidden=!root.show-hidden;root.filter();} } }
            }
            Mark { x: 21px; y: 21px; width: 32px; height: 32px; }
            Label { x: 64px; y: 12px; height: 27px; text: "komugi"; font-weight: 700; font-size: 20px; }
            Label { x: 64px; y: 39px; height: 21px; text: "agent workspace"; color: Theme.muted; font-size: 14px; }
            Rectangle {
                x: 15px; y: 76px; height: 42px; width: parent.width - 30px;
                background: new-chat.has-hover ? #ab4329 : Theme.dark ? #be4b30 : #292a26; border-radius: 9px;
                Label { x: 13px; text: "＋   新對話"; color: white; font-weight: 600; }
                new-chat := TouchArea { clicked => { root.create(false); } }
            }
            if !root.demo: Rectangle {
                x: 15px; y: 126px; width: parent.width - 30px; height: 35px;
                border-width: 1px; border-color: Theme.line; border-radius: 8px;
                background: pick-area.has-hover ? Theme.raised : transparent;
                Label { x: 13px; text: "開啟專案…"; font-size: 14px; }
                pick-area := TouchArea { enabled: !root.busy; mouse-cursor: pointer; clicked => { root.pick(); } }
                Rectangle { x: parent.width - 62px; width: 62px;
                    Label { text: "重整"; color: Theme.accent; horizontal-alignment: center; font-size: 13px; }
                    TouchArea { enabled: !root.busy; mouse-cursor: pointer; clicked => { root.refresh(); } }
                }
            }
            ListView {
                x: 11px; y: root.demo ? 127px : 160px; width: parent.width - 18px; height: parent.height - self.y - 61px;
                for row in root.entries: Rectangle {
                    height: row.id == -1 ? 52px : 39px;
                    Rectangle {
                        width: parent.width - 5px; height: 36px; border-radius: 8px;
                        background: row.active ? (Theme.dark ? #50372d : #eadfd5) : hit.has-hover && row.id != -1 ? Theme.raised : transparent;
                        if row.group: Path {
                            x: 14px; y: 11px; width: 17px; height: 14px;
                            stroke-width: 1.4px; stroke: Theme.muted;
                            commands: "M 1 1 H 7 L 10 4 H 19 V 16 H 1 Z M 1 6 H 19";
                        }
                        if row.nested: Rectangle { x: 22px; width: 1px; background: Theme.line; }
                        Label {
                            x: row.nested || row.group ? 43px : 14px;
                            width: parent.width - self.x - (row.group ? 34px : 10px);
                            y: row.id == -1 ? 13px : 0px; height: 36px;
                            text: row.title; overflow: elide;
                            color: row.id == -1 ? Theme.muted : row.active ? Theme.accent : Theme.ink;
                            font-size: row.id == -1 ? 13px : 14px;
                            font-weight: row.group || row.active ? 600 : 400;
                        }
                        if row.group: Label { x: parent.width - 25px; text: row.expanded ? "−" : "+"; }
                        hit := TouchArea { clicked => { if row.id != -1 { root.select(row.id); } } }
                        if row.id >= 0: ContextMenuArea {
                            Menu {
                                MenuItem { title: "隱藏／還原對話"; enabled: !root.busy; activated=>{root.hide-session(row.id);} }
                                MenuItem { title: "顯示／隱藏所有已隱藏對話"; activated=>{root.show-hidden=!root.show-hidden;root.filter();} }
                            }
                        }

                    }
                }
            }
            Rectangle { x: 22px; y: parent.height - 52px; width: parent.width - 44px; height: 1px; background: Theme.line; }
            Rectangle { x: 24px; y: parent.height - 30px; width: 8px; height: 8px; border-radius: 4px; background: root.watching ? #489473 : #b88543; }
            Label { x: 42px; y: parent.height - 52px; height: 52px; font-size: 13px; color: Theme.muted; text: root.demo ? "離線原型" : root.busy ? "執行中" : root.watching ? "同步中" : "Claude CLI"; }
            Rectangle {
                x: parent.width - 96px; y: parent.height - 42px; width: 78px; height: 32px;
                background: toggle.has-hover ? Theme.raised : transparent; border-radius: 7px;
                border-width: 1px; border-color: Theme.line;
                Label { text: Theme.dark ? "淺色模式" : "深色模式"; horizontal-alignment: center; font-size: 13px; }
                toggle := TouchArea { mouse-cursor: pointer; clicked => { Theme.dark = !Theme.dark; } }
            }
        }
        Rectangle {
            x: side.width; width: root.width - self.x;
            crumb := Label { x: 28px; y: 0; height: 45px; overflow: elide; color: Theme.muted; text: root.project + "   /"; width: min(185px,self.preferred-width); }
            Label { y: 0; x: 28px + crumb.width + 14px; height: 45px; text: root.heading; width: parent.width - self.x - 155px; overflow: elide; font-weight: 600; }
            Label { x: 28px; y: 37px; height: 24px; width: parent.width - 175px; color: Theme.muted; font-size: 12px; overflow: elide; text: root.demo ? "離線示範" : root.location + (root.actual-model == "" ? "" : "   ·   " + root.actual-model); }
            if root.in-project: Rectangle {
                x: parent.width - 141px; y: 18px; height: 34px; width: 119px; border-radius: 7px;
                background: add.has-hover ? Theme.sidebar : transparent; border-width: 1px; border-color: Theme.line;
                Label { text: "＋ 專案內對話"; font-size: 13px; horizontal-alignment: center; }
                add := TouchArea { clicked => { root.create(true); } }
            }
            if !root.terminal-mode: HorizontalLayout {
                x: 24px; y: 72px; width: parent.width - 48px; height: 31px; spacing: 8px;
                ComboBox { enabled: !root.busy; model: ["CLI 預設模型", "sonnet（別名）", "opus（別名）", "haiku（別名）"]; selected(v)=> {root.model-choice = self.current-index == 0 ? "" : self.current-index == 1 ? "sonnet" : self.current-index == 2 ? "opus" : "haiku";} }
                ComboBox { enabled: !root.busy; model: ["CLI 預設 effort","low","medium","high","xhigh","max"]; current-index <=> root.effort-index; }
                ComboBox { enabled: !root.busy; model: ["CLI 權限","手動確認","自動編輯","Claude Auto","Plan"]; current-index <=> root.permission-index; }
                Rectangle {
                    width: 62px; border-width: 1px; border-color: Theme.line; border-radius: 6px;
                    Label { text: "隱藏／還原"; font-size: 11px; horizontal-alignment: center; }
                    TouchArea { enabled: !root.busy; clicked=>{root.hide-chat();} }
                }
                Rectangle {
                    width: 72px; border-width: 1px; border-color: Theme.line; border-radius: 6px;
                    Label { text: root.show-hidden ? "包含隱藏 ✓" : "包含隱藏"; font-size: 11px; horizontal-alignment: center; }
                    TouchArea { clicked=>{root.show-hidden = !root.show-hidden;root.filter();} }
                }
            }
            Rectangle { y: 112px; height: 1px; background: Theme.line; }
            feed := ListView {
                visible:!root.terminal-mode;
                y: 123px; height: composer.y - self.y - (root.notice == "" ? 10px : 43px);
                for msg in root.messages: Bubble { msg: msg; blocks: root.render(msg.body); }
            }
            if !root.terminal-mode && root.messages.length == 0: Label {
                y: feed.y; height: feed.height; text: "想聊些什麼？"; font-size: 26px; horizontal-alignment: center;
            }
            if root.notice != "": Label {
                x: composer.x; width: composer.width; y: composer.y - 39px; height: 36px;
                text: root.notice; font-size: 13px; color: Theme.accent; overflow: elide; wrap: word-wrap;
            }
            composer := Rectangle {
                visible:!root.terminal-mode;
                width: min(730px, parent.width - 60px); y: parent.height - self.height - 26px; height: editor.height + 74px;
                background: Theme.dark ? #2e2f2e : white; border-width: 1px; border-color: input.has-focus ? #c29580 : Theme.line; border-radius: 17px;
                if root.draft == "": Label { x: 19px; y: 13px; height: 28px; text: "輸入訊息…"; color: Theme.muted; font-size: 16px; }
                editor := ScrollView {
                    x: 19px; y: 14px; width: parent.width - 38px;
                    height: clamp(input.preferred-height, 28px, 137px);
                    content-height: max(self.visible-height, input.preferred-height);
                    content-width: self.visible-width;
                    input := TextInput {
                        enabled: root.permission-id == ""; single-line: false; wrap: word-wrap; vertical-alignment: top;
                        font-size: 16px; color: Theme.ink; text <=> root.draft;
                        selection-background-color: #a54b32; selection-foreground-color: white;
                        key-pressed(e) => {
                            if e.text == Key.Return && !e.modifiers.shift {
                                root.send(); return accept;
                            }
                            return reject;
                        }
                        cursor-position-changed(pos) => {
                            if pos.y + editor.content-y < 0px {
                                editor.content-y = -pos.y;
                            } else if pos.y + editor.content-y > editor.visible-height - 24px {
                                editor.content-y = min(0px, max(editor.visible-height - input.height, editor.visible-height - pos.y - 24px));
                            }
                        }
                    }
                }
                Label { x: 19px; y: parent.height - 43px; height: 34px; font-size: 13px; color: Theme.muted; text: "Enter 傳送    Shift + Enter 換行"; }
                Rectangle {
                    x: parent.width - 51px; y: parent.height - 45px; height: 37px; width: 37px; border-radius: 12px;
                    background: send-area.has-hover ? #af4328 : #c65032;
                    if root.busy: Rectangle { width: 13px; height: 13px; border-radius: 2px; background: white; }
                    if !root.busy: Path { width: 15px; height: 17px; commands: "M 1 9 L 9 1 L 17 9 M 9 1 V 19"; stroke: white; stroke-width: 2px; }
                    send-area := TouchArea { clicked => { if root.busy { root.cancel(); } else { root.send(); input.focus(); } } }
                }
            }
        }
        term := TerminalView {
            visible:root.terminal-mode;
            x:side.width; y:70px; width:root.width - self.x; height:root.height - self.y;
            cells:root.terminal-cells; tabs:root.terminal-tabs; mono:Theme.mono;
            snapshot:root.terminal-text; status:root.terminal-status;
            connected:root.terminal-connected;
            cursor-visible:root.terminal-cursor-visible;
            cursor-row:root.terminal-cursor-row;cursor-col:root.terminal-cursor-col;
            choose(i)=>{root.select(i);}
            close(i)=>{root.terminal-close(i);}
            reopen=>{root.terminal-open();}
            typed(s,p)=>{root.terminal-write(s,p);}
            key(k,c,a,s)=>{root.terminal-key(k,c,a,s);}
            scroll(n)=>{root.terminal-scroll(n);}
            geometry(r,c)=>{
                root.terminal-rows=r;root.terminal-cols=c;
                root.terminal-resize(r,c);
            }
        }
        drag := TouchArea {
            x: side.width - 5px; width: 10px; mouse-cursor: col-resize;
            moved => {
                if self.pressed { root.side-width = clamp(self.x + self.mouse-x, 205px, min(420px, root.width - 510px)); }
            }
            double-clicked => { root.side-width = 253px; }
            Rectangle { width: parent.has-hover || parent.pressed ? 3px : 1px; background: parent.has-hover || parent.pressed ? Theme.accent : Theme.line; }
        }
        if root.permission-id != "": Rectangle {
            background: #11131888;
            TouchArea {}
            Rectangle {
                width: min(630px, root.width - 64px); height: min(460px,root.height - 80px);
                background: Theme.surface; border-radius: 18px; border-color: Theme.line; border-width: 1px;
                Label { x: 26px; y: 18px; height: 32px; width: parent.width - 52px; overflow: elide; font-size: 20px; font-weight: 700; text: "允許 Claude 使用 " + root.tool + "？"; }
                Label { x: 26px; y: 54px; height: 28px; width: parent.width - 52px; overflow: elide; color: Theme.muted; text: "工作目錄   " + root.location; font-size: 14px; }
                Rectangle {
                    x: 24px; y: 94px; width: parent.width - 48px; height: parent.height - 192px;
                    background: Theme.sidebar; border-radius: 10px;
                    ScrollView {
                        width: parent.width - 24px; height: parent.height - 22px;
                        content-width: self.visible-width;
                        content-height: max(self.visible-height, details.preferred-height);
                        details := TextInput {
                            text: root.args; read-only: true; single-line: false; wrap: char-wrap;
                            font-family: Theme.family; font-size: 14px; color: Theme.ink;
                            vertical-alignment: top;
                        }
                    }
                }
                Label { x: 26px; y: parent.height - 88px; height: 23px; text: "確認完整參數後再允許。這次選擇不會更改 CLI 設定。"; color: Theme.muted; font-size: 13px; }
                Rectangle {
                    x: 22px; y: parent.height - 58px; width: 91px; height: 38px;
                    Label { text: "停止任務"; horizontal-alignment: center; color: Theme.accent; }
                    TouchArea { mouse-cursor: pointer; clicked => { root.cancel(); } }
                }
                Rectangle {
                    x: parent.width - 245px; y: parent.height - 58px; width: 86px; height: 38px;
                    border-radius: 9px; border-color: Theme.line; border-width: 1px; background: no.has-hover ? Theme.raised : transparent;
                    Label { text: "拒絕"; horizontal-alignment: center; }
                    no := TouchArea { mouse-cursor: pointer; clicked => { root.answer(root.permission-id,false); } }
                }
                Rectangle {
                    x: parent.width - 146px; y: parent.height - 58px; width: 122px; height: 38px;
                    border-radius: 9px; background: yes.has-hover ? #ab4329 : #bf492b;
                    Label { text: "僅允許這次"; color: white; horizontal-alignment: center; }
                    yes := TouchArea {
                        property <string> pressed-id;
                        mouse-cursor: pointer;
                        pointer-event(e) => { if e.kind == PointerEventKind.down { self.pressed-id = root.permission-id; } }
                        clicked => { root.answer(self.pressed-id,true); }
                    }
                }
            }
        }
    }
}
