slint::slint! {
import { ScrollView, ListView, AboutSlint, LineEdit, ComboBox, Palette as WidgetPalette } from "std-widgets.slint";
export struct Entry { title:string, sub:string, amount:string, tag:string, risk:int, checked:bool, id:int, fraction:float }
export global Palette {
    in-out property<bool> dark:true;
    out property<color> base:dark ? #10141c : #f5f6f9;
    out property<color> panel:dark ? #181e29 : #ffffff;
    out property<color> line:dark ? #2b3443 : #dce1ea;
    out property<color> ink:dark ? #f3f5fb : #152033;
    out property<color> mute:dark ? #a3afc3 : #51617b;
    out property<color> hot:dark ? #ff9869 : #b64317;
    out property<color> mint:dark ? #6bd8bc : #03705a;
    out property<color> hover:dark ? #242e3e : #ebeff5;
}
// Coordinates use the same 292 by 162 view box as the two SVG layers.
component OrbitDot inherits Rectangle {
    in property<angle> phase;
    in property<bool> outer: false;
    private property<duration> period: outer ? 18s : 12s;
    private property<angle> theta: phase + 360deg * (Math.mod(animation-tick(), period) / period);
    in property<color> tint;
    Rectangle {
        background: root.tint;
        width: parent.height * (root.outer ? 4 : 8) / 162;
        height: self.width;
        border-radius: self.width / 2;
        x: parent.width * (146 + (root.outer ? 137 : 107) * Math.cos(root.theta)) / 292 - self.width / 2;
        y: parent.height * (99 + (root.outer ? 48 : 39) * Math.sin(root.theta)) / 162 - self.height / 2;
    }
}
component ScanArtwork inherits Rectangle {
    height: 154px;
    Rectangle {
        width: self.height * 292 / 162;
        height: parent.height;
        Image { width: 100%; height: 100%; image-fit: fill; source: @image-url("orbits.svg"); }
        OrbitDot { phase: 200deg; tint: #60cfb9; }
        OrbitDot { phase: 33deg; tint: #ff925f; }
        OrbitDot { phase: 300deg; outer: true; tint: #ff925f; }
        OrbitDot { phase: 122deg; outer: true; tint: #60cfb9; }
        // The disks occlude each dot as it passes behind the stack.
        Image { width: 100%; height: 100%; image-fit: fill; source: @image-url("radar.svg"); }
    }
}
component Txt inherits Text {
    color:Palette.ink;font-family:"Segoe UI";font-size:14px;vertical-alignment:center;overflow:elide;
}
component Btn inherits Rectangle{
    in property<string> label;
    in property<bool> primary:false;
    in property<bool> danger:false;
    in property<bool> active:true;
    callback tap();
    height:38px;width:label-txt.preferred-width + 38px;
    border-radius:8px;
    background:danger ? #ff736c : primary ? (area.has-hover ? #ffac87 : #ff905f) : (area.has-hover ? Palette.hover : Palette.panel);
    border-width:primary || danger ? 0px : 1px;border-color:Palette.line;
    opacity:active ? 1 : 0.42;
    label-txt:=Txt{text:root.label;font-size:13px;font-weight:600;horizontal-alignment:center;color:root.primary || root.danger ? #271913 : Palette.ink;}
    area:=TouchArea{enabled:root.active;mouse-cursor:pointer;clicked=>{root.tap();}}
}
component Nav inherits Rectangle{
    in property<string> label;in property<bool> chosen;in property<string> glyph;
    callback tap();
    height:42px;border-radius:8px;
    background:chosen ? (Palette.dark ? #392a29 : #ffede4) : hit.has-hover ? Palette.hover : transparent;
    HorizontalLayout{padding-left:12px;spacing:12px;
        Txt{text:root.glyph;font-family:"Segoe MDL2 Assets";font-size:17px;width:20px;color:root.chosen ? Palette.hot : Palette.mute;}
        Txt{text:root.label;color:root.chosen ? Palette.hot : Palette.ink;font-weight:600;}
    }
    hit:=TouchArea{mouse-cursor:pointer;clicked=>{root.tap();}}
}
export component App inherits Window {
    title:"RustyCleaner";icon:@image-url("mark.png"); preferred-width:1100px;preferred-height:750px;min-width:940px;min-height:650px;
    background:Palette.base;default-font-family:"Segoe UI";
    in-out property<[Entry]> rows;
    in-out property<[string]> drives;
    in-out property<[string]> filters;
    in-out property<int> drive;
    in-out property<int> filter;
    in-out property<int> page;
    in-out property<bool> busy;
    in-out property<bool> checking-updates;
    in-out property<bool> scanning;
    in-out property<float> scan-progress: -1;
    in-out property<string> scan-phase;
    in-out property<string> map-path;
    in-out property<bool> below-root;
    in-out property<bool> scanned;
    in-out property<bool> any;
    in-out property<bool> dark <=> Palette.dark;
    init => { WidgetPalette.color-scheme = root.dark ? ColorScheme.dark : ColorScheme.light; }
    changed dark => { WidgetPalette.color-scheme = root.dark ? ColorScheme.dark : ColorScheme.light; }
    in-out property<string> location;
    in-out property<string> storage;
    in-out property<float> used;
    in-out property<string> summary;
    in-out property<string> status;
    in-out property<string> selection;
    in-out property<string> query;
    in-out property<int> modal;
    in-out property<int> scroll-token;
    in-out property<bool> repaint-flip;
    in-out property<bool> settings-bad;
    in-out property<string> heading;
    in-out property<string> detail;
    in-out property<string> confirm;
    callback action(string);
    callback click-row(int,bool);
    callback change-drive(int);
    callback change-filter(int);
    callback navigate(int);
    HorizontalLayout{
        Rectangle{width:220px;background:Palette.panel;
            VerticalLayout{padding:16px;spacing:5px;
                HorizontalLayout{padding-left:7px;spacing:10px;height:60px;
                    Rectangle{width:35px;Image{source:@image-url("mark.png");width:35px;height:35px;}}
                    Txt{text:"RustyCleaner";font-size:21px;font-weight:700;letter-spacing:-0.8px;}
                }
                Rectangle{height:16px;}
                Txt{text:"WORKSPACE";font-size:11px;color:Palette.mute;font-weight:600;letter-spacing:1.5px;height:32px;x:8px;}
                Nav{label:"Cleanup";glyph:"\u{e74d}";chosen:root.page==0;tap=>{root.navigate(0);}}
                Nav{label:"Space map";glyph:"\u{e9d2}";chosen:root.page==1;tap=>{root.navigate(1);}}
                Nav{label:"Protected";glyph:"\u{ea18}";chosen:root.page==2;tap=>{root.navigate(2);}}
                Nav{label:"Activity logs";glyph:"\u{e81c}";tap=>{root.action("logs");}}
                Rectangle{}
                Rectangle{height:1px;background:Palette.line;}
                Nav{label:"About";glyph:"\u{e946}";tap=>{root.action("about");}}
                Nav{label:root.dark ? "Light mode" : "Dark mode";glyph:root.dark ? "\u{e706}" : "\u{e708}";tap=>{root.action("theme");}}
                Txt{text:"RustyCleaner   /   2.1.1";color:Palette.mute;font-size:12px;height:22px;horizontal-alignment:center;}
                Rectangle{
                    height:32px;border-radius:8px;
                    background:upd-hit.has-hover && !root.checking-updates && !root.busy ? #ffac87 : #ff905f;
                    opacity:root.checking-updates || root.busy ? 0.42 : 1;
                    HorizontalLayout{alignment:center;spacing:7px;
                        Txt{text:"\u{e72c}";font-family:"Segoe MDL2 Assets";font-size:12px;color:#271913;}
                        Txt{text:root.checking-updates ? "Checking…" : "Check for updates";font-size:12px;font-weight:600;color:#271913;}
                    }
                    upd-hit:=TouchArea{enabled:!root.checking-updates && !root.busy;mouse-cursor:pointer;clicked=>{root.action("check-updates");}}
                }
            }
        }
        Rectangle{width:1px;background:Palette.line;}
        VerticalLayout{padding-left:26px;padding-right:26px;padding-top:22px;padding-bottom:18px;spacing:15px;
            HorizontalLayout{height:42px;spacing:10px;
                Txt{text:root.page==0 ? "Cleanup" : root.page==1 ? "Space map" : "Protected folders";font-size:26px;font-weight:700;letter-spacing:-0.5px;}
                if root.page!=2: ComboBox{width:125px;model:root.drives;enabled:!root.busy;current-index <=> root.drive;selected(v)=>{root.change-drive(self.current-index);}}
                if root.page!=2: Btn{label:"Folder…";active:!root.busy;tap=>{root.action("folder");}}
                if root.page!=2: Btn{primary:true;label:root.scanning ? "Cancel scan" : root.scanned ? "Scan again" : "Start scan";active:!root.busy || root.scanning;tap=>{root.action("scan");}}
                if root.page==2 && root.settings-bad: Btn{danger:true;label:"Reset settings";active:!root.busy;tap=>{root.action("reset-settings-prompt");}}
                if root.page==2: Btn{primary:true;label:"+  Protect folder";active:!root.busy;tap=>{root.action("add");}}
            }
            if root.page!=2: Rectangle{height:88px;border-radius:12px;background:Palette.panel;border-width:1px;border-color:Palette.line;
                VerticalLayout{padding:18px;spacing:12px;
                    HorizontalLayout{spacing:16px;
                        Txt{text:root.location;font-size:15px;font-weight:600;}
                        Txt{text:root.storage;color:Palette.mute;horizontal-alignment:right;min-width:235px;}
                    }
                    Rectangle{height:8px;border-radius:4px;background:Palette.line;Rectangle{x:0px;width:parent.width*root.used;border-radius:4px;background:Palette.hot;}}
                }
            }
            if root.page==2: Txt{height:50px;wrap:word-wrap;overflow:clip;color:Palette.mute;text:"RustyCleaner skips these folders and their contents. Windows system paths, links and Git projects have additional built-in protection.";}
            if root.scanning || (!root.scanned && root.page!=2): Rectangle{
                VerticalLayout{alignment:center;spacing:10px;
                    ScanArtwork {}
                    Txt{text:root.scanning ? root.scan-phase + "…" : "What’s taking up space?";horizontal-alignment:center;font-size:23px;font-weight:600;}
                    if root.scanning: Rectangle {
                        height: 22px;
                        Rectangle {
                            width: min(390px, parent.width * 0.72);
                            height: 10px;
                            border-radius: 5px;
                            background: Palette.line;
                            clip: true;
                            Rectangle {
                                property <float> wave: (1 - Math.cos(360deg * (Math.mod(animation-tick(), 2.4s) / 2.4s))) / 2;
                                x: root.scan-progress < 0 ? (parent.width - self.width) * wave : 0px;
                                width: parent.width * (root.scan-progress < 0 ? 0.30 : root.scan-progress);
                                height: parent.height;
                                border-radius: 5px;
                                background: @linear-gradient(90deg, #ed6229, #ffae57);
                                animate width { duration: 140ms; easing: linear; }
                            }
                        }
                    }
                    Txt{text:root.scanning ? root.status : "Start a read-only scan, then choose which files to remove.";horizontal-alignment:center;color:Palette.mute;height:26px;}
                }
            }
            if !root.scanning && (root.scanned || root.page==2): VerticalLayout{spacing:12px;
                if root.page==0: HorizontalLayout{height:36px;spacing:8px;
                    ComboBox{model:root.filters;width:156px;enabled:!root.busy;current-index <=> root.filter;selected(v)=>{root.change-filter(self.current-index);}}
                    LineEdit{placeholder-text:"Filter by name or path";enabled:!root.busy;text <=> root.query;edited(v)=>{root.action("filter");}}
                    Btn{label:"Select safe";active:!root.busy;tap=>{root.action("safe");}}
                    Btn{label:"Clear";active:root.any && !root.busy;tap=>{root.action("clear");}}
                }
                if root.page==1: HorizontalLayout {
                    spacing: 9px; height: 38px;
                    Btn { label:"Root"; active:root.below-root; tap=>{root.action("map-root");} }
                    Btn { label:"Up"; active:root.below-root; tap=>{root.action("map-up");} }
                    Txt { text:root.map-path; font-weight:600; }
                    Btn { label:"Open folder"; tap=>{root.action("map-open");} }
                }
                if root.page!=2: Txt{height:18px;text:root.summary;color:Palette.mute;font-size:12px;}
                Rectangle{border-width:1px;border-color:Palette.line;background:Palette.panel;border-radius:10px;clip:true;
                    if root.rows.length==0: Txt{text:root.page==2 ? "No custom exclusions yet." : "No matching items.";horizontal-alignment:center;color:Palette.mute;}
                    ListView{
                        property<string> displayed-folder: root.map-path;
                        property<int> list-token: root.scroll-token;
                        changed displayed-folder => { self.viewport-y = 0px; }
                        changed list-token => { self.viewport-y = 0px; }
                        for row in root.rows: Rectangle{
                            height:62px;background:hit.has-hover ? Palette.hover : transparent;
                            Rectangle{y:parent.height - 1px;height:1px;background:Palette.line;}
                            if root.page==1: Rectangle{x:0px;height:3px;y:parent.height - 4px;width:parent.width*row.fraction;background:Palette.hot;}
                            hit:=TouchArea{mouse-cursor:pointer;clicked=>{root.click-row(row.id,false);}}
                            HorizontalLayout{padding-left:14px;padding-right:14px;spacing:13px;
                                if root.page==0: Rectangle{width:20px;Rectangle{width:20px;height:20px;border-radius:5px;
                                    border-color:row.checked ? Palette.hot : Palette.mute;border-width:row.risk>=3 ? 0px : 1px;background:row.checked ? Palette.hot : transparent;
                                    Txt{font-family:"Segoe MDL2 Assets";font-size:13px;text:row.risk==3 ? "\u{e8a7}" : row.checked ? "\u{e73e}" : "";font-weight:600;horizontal-alignment:center;color:row.checked ? Palette.base : Palette.mute;}
                                    TouchArea{mouse-cursor:pointer;clicked=>{root.click-row(row.id,true);}}}
                                }
                                VerticalLayout{padding-top:9px;padding-bottom:9px;
                                    Txt{text:row.title;font-weight:600;}
                                    Txt{text:row.sub;color:Palette.mute;font-size:12px;}
                                }
                                Txt{width:104px;text:row.tag;horizontal-alignment:right;font-size:12px;font-weight:600;color:row.risk==0 ? Palette.mint : row.risk==1 ? Palette.hot : Palette.mute;}
                                if root.page!=2: Txt{width:92px;text:row.amount;horizontal-alignment:right;font-weight:600;}
                            }
                        }
                    }
                }
            }
            if root.page==0 && root.scanned && !root.scanning: HorizontalLayout{height:42px;spacing:10px;
                Txt{text:root.selection;font-size:16px;font-weight:600;}
                if root.busy: Btn{label:"Cancel";tap=>{root.action("cancel");}}
                Btn{label:"Test run";active:root.any && !root.busy;tap=>{root.action("test");}}
                Btn{label:"Clean selected";primary:true;active:root.any && !root.busy;tap=>{root.action("clean");}}
            }
            Rectangle{height:1px;background:Palette.line;}
            Txt{text:root.scanning ? "Read-only scan  ·  You can cancel at any time" : root.page==1 && root.scanned ? "Space map   ·   Each level shows only its immediate folders and files." : root.status;color:Palette.mute;height:19px;font-size:12px;}
        }
    }
    if root.modal>0: Rectangle{background:#070b13b8;TouchArea{}
        Rectangle{width:600px;height:root.modal==5 ? 470px : 400px;border-radius:16px;background:Palette.panel;border-color:Palette.line;border-width:1px;
            VerticalLayout{padding:25px;spacing:16px;
                if root.modal!=5: Txt{text:root.heading;font-weight:700;font-size:21px;height:32px;}
                if root.modal==5: HorizontalLayout{spacing:14px;height:110px;
                    VerticalLayout{alignment:center;spacing:4px;
                        Txt{text:root.heading;font-weight:700;font-size:21px;height:30px;}
                        Txt{text:"Version 2.1.1   ·   MIT License";color:Palette.mute;font-size:12px;height:18px;}
                        Txt{text:"Side project by Rainers Drozda (Finland)";color:Palette.hot;font-size:12px;font-weight:600;height:18px;}
                    }
                    Rectangle{
                        width:150px;height:110px;border-radius:10px;background:Palette.base;border-width:1px;border-color:Palette.line;clip:true;
                        AboutSlint{width:100%;height:100%;}
                    }
                }
                if root.modal==5: Rectangle{height:1px;background:Palette.line;}
                scroll:=ScrollView{viewport-width:self.visible-width;viewport-height:body.preferred-height;
                    body:=Text{x:0px;y:0px;height:self.preferred-height;width:scroll.visible-width - 12px;text:root.detail;wrap:word-wrap;color:Palette.ink;font-family:"Segoe UI";font-size:14px;}
                }
                HorizontalLayout{spacing:10px;height:40px;
                    Btn{label:"Close";tap=>{root.modal=0;}}
                    if root.modal==1: Btn{label:"Show folder";tap=>{root.action("show");}}
                    Rectangle{}
                    if root.confirm!="": Btn{label:root.confirm;danger:root.modal==2 || root.modal==6;primary:root.modal!=2 && root.modal!=6;tap=>{root.action("confirm");}}
                }
            }
        }
    }
    // Toggling repaint-flip drops one 1px transparent conditional item, triggering Slint's
    // force_screen_refresh so softbuffer blits the full client area after Windows restores
    // a minimized window whose DWM surface was cleared.
    if root.repaint-flip: Rectangle { x: 0px; y: 0px; width: 1px; height: 1px; background: transparent; }
    if !root.repaint-flip: Rectangle { x: 0px; y: 0px; width: 1px; height: 1px; background: transparent; }
}
}
