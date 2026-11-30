using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Text;
using System.Threading.Tasks;
using Microsoft.Web.WebView2.Core;
using Data = System.Collections.Generic.Dictionary<string, object>;

// Everything here targets one WebView renderer. No desktop-wide capture, OS input or system clipboard.
internal sealed class BrowserInput
{
    private readonly CoreWebView2 core;
    private readonly BrowserViewport.Page layout;
    private int width, height, generation;
    private readonly Dictionary<string,int> handles = new Dictionary<string,int>();
    private readonly Dictionary<string,BrowserFiles.Target> files = new Dictionary<string,BrowserFiles.Target>();
    internal readonly List<object> Refs = new List<object>();
    private sealed class Press
    {
        internal Guid Id;
        internal string Button;
        internal int Count, Width, Height;
        internal SizeF Scale;
    }
    private Press pressed;
    private readonly Action pointerFailed;
    private System.Windows.Forms.Timer orphan;
    private Task releasing=Task.FromResult(true);
    internal BrowserInput(CoreWebView2 document,BrowserViewport.Page page,Action failed) { core=document; layout=page; pointerFailed=failed; }
    internal void Reset() { handles.Clear(); files.Clear(); Refs.Clear(); }
    internal BrowserFiles.Target File(string handle, bool upload)
    {
        BrowserFiles.Target target;
        if (!files.TryGetValue(handle,out target) || target.Upload != upload) throw new InvalidOperationException();
        return target;
    }
    internal string AddGesture(BrowserFiles.Target target)
    {
        Reset();
        string handle = "p" + (++generation) + ":0";
        files.Add(handle,target);
        Refs.Add(new { @ref=handle, role=target.Upload ? "button" : "link",label=target.Label,actions=new[]{target.Upload ? "upload" : "click"} });
        return handle;
    }
    internal void Frame(int w, int h) { width = w; height = h; }
    private async Task<Data> Call(string method,object args)
    {
        var result = await core.CallDevToolsProtocolMethodAsync(method,BrowserProtocol.Json.Serialize(args));
        return BrowserProtocol.Map(BrowserProtocol.Json.DeserializeObject(result));
    }
    private static string Field(Data map, string key)
    {
        object value;
        if (!map.TryGetValue(key,out value) || !(value is Data)) return "";
        var field = (Data)value;
        return field.TryGetValue("value",out value) && value is string ? (string)value : "";
    }
    internal async Task<string> ContextLink(Data point)
    {
        int px=BrowserProtocol.Int(point,"x",0,width-1),py=BrowserProtocol.Int(point,"y",0,height-1);
        var scale=await ViewportScale(width,height);
        var link=await ReadPoint(px*scale.Width,py*scale.Height,
            "function(){let el=this.nodeType===1?this:this.parentElement;while(el){const a=el.closest('a[href],area[href]');if(a){try{return new URL(a.getAttribute('href'),a.baseURI).href}catch{return null}}el=el.getRootNode().host}return null}");
        return link!=null && link.Length<=2048 && BrowserRuntime.Website(link)?link:null;
    }

    // Chromium exposes the resolved CSS keyword, while 'auto' depends on what is under the
    // pointer. Test the two adjacent glyphs so empty padding keeps the normal arrow.
    private const string CursorAtPoint=@"function(x,y) {
        const el=this.nodeType===1?this:this.parentElement;
        if (!el) return 'default';
        const style=getComputedStyle(el);
        const keyword=style.cursor.match(/([a-z-]+)$/)?.[1];
        if (keyword && keyword!=='auto') return keyword;
        if (el.closest('a[href],area[href]')) return 'pointer';
        const text=style.writingMode.startsWith('vertical')?'vertical-text':'text';
        if (el.isContentEditable) return text;
        if (style.userSelect==='none' || el.closest('button,select,option')) return 'default';
        const frames=[];
        for(let w=window;w!==w.top;w=w.parent){
            const frame=w.frameElement;
            if (!frame) return 'default';
            frames.push(frame);
        }
        for(const frame of frames.reverse()){
            const r=frame.getBoundingClientRect();
            x=(x-r.left)*frame.offsetWidth/r.width-frame.clientLeft;
            y=(y-r.top)*frame.offsetHeight/r.height-frame.clientTop;
        }
        const doc=el.ownerDocument,root=el.getRootNode();
        const caret=doc.caretPositionFromPoint(x,y,{shadowRoots:root.host?[root]:[]});
        const node=caret?.offsetNode;
        if(node?.nodeType!==3 || !el.contains(node)) return 'default';
        const i=caret.offset, range=doc.createRange();
        range.setStart(node,Math.max(0,i-1));
        range.setEnd(node,Math.min(node.length,i+1));
        return Array.from(range.getClientRects()).some(r=>x>=r.left && x<r.right && y>=r.top && y<r.bottom)?text:'default';
    }";

    private async Task<string> ReadPoint(double x,double y,string read)
    {
        var hit=await Call("DOM.getNodeForLocation",new {x=(int)Math.Floor(x),y=(int)Math.Floor(y)});
        if(!hit.ContainsKey("backendNodeId") || !hit.ContainsKey("frameId")) return null;
        var world=await Call("Page.createIsolatedWorld",new {frameId=hit["frameId"],worldName="homelab-browser-context"});
        var group="context-"+Guid.NewGuid().ToString("N");
        string resultValue=null;
        Exception failure=null;
        try {
            var node=BrowserProtocol.Map((await Call("DOM.resolveNode",new {
                backendNodeId=hit["backendNodeId"],executionContextId=world["executionContextId"],objectGroup=group
            }))["object"]);
            var result=BrowserProtocol.Map((await Call("Runtime.callFunctionOn",new {objectId=node["objectId"],returnByValue=true,
                functionDeclaration=read,arguments=new[]{new {value=x},new {value=y}} }))["result"]);
            object value;
            resultValue=result.TryGetValue("value",out value)?value as string:null;
        } catch (Exception e) { failure=e; }
        await Call("Runtime.releaseObjectGroup",new {objectGroup=group});
        if (failure!=null) throw new InvalidOperationException("Page target changed.",failure);
        return resultValue;
    }
    internal async Task<string> Hover(Data command)
    {
        if (pressed!=null || layout.UsesTouch) return "default";
        int px=BrowserProtocol.Int(command,"x",0,width-1),py=BrowserProtocol.Int(command,"y",0,height-1);
        var scale=await ViewportScale(width,height);
        double x=px*scale.Width,y=py*scale.Height;
        await Mouse("mouseMoved",x,y,"none",0,0);
        try { return await ReadPoint(x,y,CursorAtPoint) ?? "default"; }
        catch (Exception) { return "default"; } // Navigation can invalidate a hit after a successful move.
    }
    internal async Task<string> Outline(bool uploads, bool downloads)
    {
        Reset();
        generation++;
        var frame = BrowserProtocol.Map(BrowserProtocol.Map((await Call("Page.getFrameTree",new {}))["frameTree"])["frame"]);
        var nodes = (object[])(await Call("Accessibility.getFullAXTree",new { frameId = (string)frame["id"], depth = 12 }))["nodes"];
        var outline = new StringBuilder();
        foreach (var entry in nodes) {
            var node = BrowserProtocol.Map(entry);
            object ignored;
            if (node.TryGetValue("ignored",out ignored) && Object.Equals(ignored,true)) continue;
            string role = Field(node,"role"), label = Field(node,"name");
            if (label.Length > 256) label = label.Substring(0,256);
            if (role.Length > 64 || outline.Length >= 12000) break;
            if (!String.IsNullOrEmpty(label)) outline.AppendLine(role + " " + label);
            object backend;
            if (handles.Count >= 100 || !node.TryGetValue("backendDOMNodeId",out backend) || !(backend is int)) continue;
            string action;
            if (node.ContainsKey("frameId") && !Object.Equals(node["frameId"],frame["id"])) continue;
            if (role == "link" || role == "checkbox" || role == "radio" || role == "tab")
                action = "click";
            else if (role == "button" || role == "textbox" || role == "searchbox") {
                var described = BrowserProtocol.Map((await Call("DOM.describeNode",new { backendNodeId=(int)backend, depth=0 }))["node"]);
                var local = described["localName"] as string;
                action = role == "button" ? "click" : "type";
                if (local == "input") {
                    var attrs = described["attributes"] as object[];
                    var type = "text";
                    for (int a=0; attrs != null && a+1<attrs.Length; a+=2)
                        if (Object.Equals(attrs[a],"type")) type = Convert.ToString(attrs[a+1]).ToLowerInvariant();
                    if (type == "file") {
                        if (!uploads) continue;
                        action = "upload";
                    } else if (action == "type" && !new [] {"text","email","search","url","tel"}.Contains(type)) continue;
                } else if (action == "type" && local != "textarea") continue;
            } else continue;
            var reference = "p" + generation + ":" + handles.Count;
            handles.Add(reference,(int)backend);
            if (action == "upload" || (downloads && role == "link")) {
                var target = new BrowserFiles.Target { Node=(int)backend, Upload=action=="upload", Label=label };
                if (!target.Upload) {
                    var properties=node.ContainsKey("properties") ? node["properties"] as object[] : null;
                    foreach (var raw in properties ?? new object[0]) {
                        var property=BrowserProtocol.Map(raw);
                        if (Object.Equals(property["name"],"url")) target.Href=Field(property,"value");
                    }
                }
                if (target.Upload || BrowserRuntime.Website(target.Href)) files.Add(reference,target);
            }
            Refs.Add(new Dictionary<string,object> { {"ref",reference},{"role",role},{"label",label},{"actions",new[]{action}} });
        }
        return outline.ToString();
    }
    internal async Task<object> Clipboard(Data operation)
    {
        switch (BrowserProtocol.Str(operation,"kind",8)) {
            case "paste":
                await Call("Input.insertText",new { text = BrowserProtocol.Str(operation,"text",8192) });
                return new { ok=true,text="" };
            case "copy":
            case "read":
                var selection = await core.ExecuteScriptAsync("String(window.getSelection()).slice(0,8192)");
                return new { ok=true,text=BrowserProtocol.Json.Deserialize<string>(selection) ?? "" };
            default: throw new InvalidDataException();
        }
    }
    private static int Modifiers(Data command)
    {
        object item;
        if (!command.TryGetValue("modifiers",out item)) return 0;
        var flags=item as object[];
        if (flags==null || flags.Length>4) throw new InvalidDataException();
        int mask=0;
        foreach (var value in flags) {
            switch(value as string) {
                case "alt": mask|=1; break;
                case "ctrl": mask|=2; break;
                case "super": mask|=4; break;
                case "shift": mask|=8; break;
                default: throw new InvalidDataException();
            }
        }
        return mask;
    }
    private static int ButtonMask(string button)
    {
        switch(button) {
            case "left": return 1;
            case "right": return 2;
            case "middle": return 4;
            default: throw new InvalidDataException();
        }
    }
    private async Task<SizeF> ViewportScale(int pixelsWide,int pixelsHigh)
    {
        if (pixelsWide<=0 || pixelsHigh<=0) throw new InvalidOperationException();
        var viewport=BrowserProtocol.Map((await Call("Page.getLayoutMetrics",new {}))["cssVisualViewport"]);
        return new SizeF(Convert.ToSingle(viewport["clientWidth"])/pixelsWide,Convert.ToSingle(viewport["clientHeight"])/pixelsHigh);
    }
    private void ClearPress()
    {
        pressed=null;
        if (orphan!=null) { orphan.Dispose(); orphan=null; }
    }
    internal Task CancelPointer()
    {
        if (pressed!=null) {
            string button=pressed.Button;
            ClearPress();
            // Releasing outside the page must not activate the link or file field under the original press.
            releasing=Mouse("mouseReleased",-1,-1,button,0,0);
        }
        return releasing;
    }
    internal async void InvalidatePointer()
    {
        try { await CancelPointer(); }
        catch { pointerFailed(); }
    }
    private void RenewPress()
    {
        if (orphan==null) {
            orphan=new System.Windows.Forms.Timer {Interval=120000};
            orphan.Tick+=delegate { InvalidatePointer(); };
        }
        orphan.Stop(); orphan.Start();
    }
    internal Func<double?,double?,Task> BeforeFileClick;
    internal async Task OperatorAct(Data command,Func<bool> authorized)
    {
        var action=BrowserProtocol.Str(command,"action",16);
        if (!action.StartsWith("pointer_",StringComparison.Ordinal)) {
            if (action!="move" || pressed==null) await Act(command);
            return;
        }
        Guid id=Guid.ParseExact(BrowserProtocol.Str(command,"gestureId",36),"D");
        bool down=action=="pointer_down";
        var press=pressed;
        if (!down && (press==null || press.Id!=id)) return;
        if (action=="pointer_cancel") { await CancelPointer(); return; }
        if (down) {
            if (press!=null && press.Id==id) return;
            await CancelPointer();
            press=new Press { Id=id, Button=command.ContainsKey("button")?BrowserProtocol.Str(command,"button",6):"left",
                Count=command.ContainsKey("clickCount")?BrowserProtocol.Int(command,"clickCount",1,3):1 };
        } else if (action!="pointer_move" && action!="pointer_up") throw new InvalidDataException();
        int buttons=ButtonMask(press.Button);
        int mods=Modifiers(command);
        int w=width,h=height;
        int pixelX=BrowserProtocol.Int(command,"x",0,w-1), pixelY=BrowserProtocol.Int(command,"y",0,h-1);
        if (press.Width!=w || press.Height!=h) {
            press.Scale=await ViewportScale(w,h);
            press.Width=w; press.Height=h;
        }
        if (!authorized() || !down && pressed!=press) throw new InvalidOperationException();
        double x=pixelX*press.Scale.Width,y=pixelY*press.Scale.Height;
        if (action=="pointer_up") {
            if (command.ContainsKey("button") && BrowserProtocol.Str(command,"button",6)!=press.Button) throw new InvalidDataException();
            int count=command.ContainsKey("clickCount")?BrowserProtocol.Int(command,"clickCount",1,3):press.Count;
            ClearPress();
            releasing=Mouse("mouseReleased",x,y,press.Button,count,0,mods);
            await releasing;
        } else {
            pressed=press;
            RenewPress();
            await Mouse(down?"mousePressed":"mouseMoved",x,y,press.Button,down?press.Count:0,buttons,mods);
        }
    }
    internal async Task Act(Data command)
    {
        var action = BrowserProtocol.Str(command,"action",12);
        if (action == "type_text") {
            await Call("Input.insertText",new { text=BrowserProtocol.Str(command,"text",4000) });
            return;
        }
        if (action == "key") {
            await Key(BrowserProtocol.Str(command,"key",16),Modifiers(command));
            return;
        }
        if (action == "click" || action == "type") {
            int handle;
            if (!handles.TryGetValue(BrowserProtocol.Str(command,"ref",32),out handle)) throw new InvalidOperationException();
            if (action == "type") {
                await Call("DOM.focus",new { backendNodeId = handle });
                if (BrowserProtocol.Bool(command,"replace")) await Key("a",2);
                await Call("Input.insertText",new { text=BrowserProtocol.Str(command,"text",4000) });
                return;
            }
            var box = BrowserProtocol.Map((await Call("DOM.getBoxModel",new { backendNodeId=handle }))["model"]);
            var quad = (object[])box["content"];
            double x = (Convert.ToDouble(quad[0]) + Convert.ToDouble(quad[4]))/2;
            double y = (Convert.ToDouble(quad[1]) + Convert.ToDouble(quad[5]))/2;
            await Click(x,y,"left",1);
            return;
        }
        int pixelX = BrowserProtocol.Int(command,"x",0,width-1);
        int pixelY = BrowserProtocol.Int(command,"y",0,height-1);
        var scale=await ViewportScale(width,height);
        double scaleX=scale.Width,scaleY=scale.Height;
        double posX = pixelX * scaleX, posY = pixelY * scaleY;
        switch (action) {
            case "click_at":
                var button = command.ContainsKey("button") ? BrowserProtocol.Str(command,"button",6) : "left";
                if (button != "left" && button != "middle" && button != "right") throw new InvalidDataException();
                await Click(posX,posY,button,command.ContainsKey("count") ? BrowserProtocol.Int(command,"count",1,2) : 1);
                break;
            case "move": await Mouse("mouseMoved",posX,posY,"none",0,0); break;
            case "drag":
                double toX = BrowserProtocol.Int(command,"toX",0,width-1)*scaleX;
                double toY = BrowserProtocol.Int(command,"toY",0,height-1)*scaleY;
                await Mouse("mousePressed",posX,posY,"left",1,1);
                var failure = (Exception)null;
                try { await Mouse("mouseMoved",toX,toY,"left",1,1); }
                catch (Exception error) { failure = error; }
                await Mouse("mouseReleased",toX,toY,"left",1,0);
                if (failure != null) throw new InvalidOperationException("Page drag was interrupted.",failure);
                break;
            case "scroll":
                await Call("Input.dispatchMouseEvent",new { type="mouseWheel",x=posX*layout.InputScale,y=posY*layout.InputScale,
                    deltaX=BrowserProtocol.Int(command,"deltaX",-2400,2400),deltaY=BrowserProtocol.Int(command,"deltaY",-2400,2400) });
                break;
            default: throw new InvalidDataException();
        }
    }
    private async Task Click(double x,double y,string button,int count)
    {
        await Mouse("mousePressed",x,y,button,count,button=="left" ? 1 : button=="right" ? 2 : 4);
        await Mouse("mouseReleased",x,y,button,count,0);
    }
    private async Task<Data> Mouse(string type,double x,double y,string button,int clickCount,int buttons,int modifiers=0)
    {
        if(type=="mouseReleased" && button=="left" && clickCount>0 && BeforeFileClick!=null) await BeforeFileClick(x,y);
        // Hit testing and frame input have already been mapped to page CSS coordinates.
        // Chromium dispatches the gesture in the scaled view's displayed DIPs.
        x*=layout.InputScale; y*=layout.InputScale;
        if(layout.UsesTouch && button=="left") {
            string phase=type=="mousePressed" ? "touchStart" : type=="mouseMoved" ? "touchMove" :
                clickCount==0 && x<0 ? "touchCancel" : "touchEnd";
            var points=phase=="touchStart" || phase=="touchMove" ? new object[]{new {x,y,id=1,radiusX=1,radiusY=1,force=1}} : new object[0];
            return await Call("Input.dispatchTouchEvent",new {type=phase,touchPoints=points,modifiers});
        }
        if(layout.UsesTouch && type=="mouseMoved" && button=="none") return new Data();
        return await Call("Input.dispatchMouseEvent",new { type,x,y,button,clickCount,buttons,modifiers });
    }
    private static readonly Dictionary<string,int> keyCodes = new Dictionary<string,int> {
        {"BackSpace",8},{"Tab",9},{"Return",13},{"Escape",27},{"space",32},{"Page_Up",33},{"Page_Down",34},
        {"End",35},{"Home",36},{"Left",37},{"Up",38},{"Right",39},{"Down",40},{"Delete",46}
    };
    private static readonly Dictionary<string,string> keyNames = new Dictionary<string,string> {
        {"BackSpace","Backspace"},{"Return","Enter"},{"space"," "},{"Page_Up","PageUp"},{"Page_Down","PageDown"},
        {"Left","ArrowLeft"},{"Up","ArrowUp"},{"Right","ArrowRight"},{"Down","ArrowDown"}
    };
    private async Task Key(string key,int modifiers)
    {
        int code;
        if (!keyCodes.TryGetValue(key,out code)) {
            if (key.Length == 1 && (key[0] >= 'a' && key[0] <= 'z' || key[0] >= '0' && key[0] <= '9')) code = Char.ToUpperInvariant(key[0]);
            else if (key.StartsWith("F",StringComparison.Ordinal) && Int32.TryParse(key.Substring(1),out code) && code>=1 && code<=12) code += 111;
            else throw new InvalidDataException();
        }
        if(key=="Return" && modifiers==0 && BeforeFileClick!=null) await BeforeFileClick(null,null);
        // The shared clipboard commands operate on the page selection. Never use the system clipboard.
        if ((modifiers & 6) != 0 && (key == "c" || key == "v" || key == "x")) throw new InvalidOperationException();
        string name;
        if (!keyNames.TryGetValue(key,out name)) name=key;
        string text = modifiers == 0 && (key=="Return" || key=="space") ? (key=="Return" ? "\r" : " ") : "";
        await Call("Input.dispatchKeyEvent",new { type=text=="" ? "rawKeyDown" : "keyDown",key=name,windowsVirtualKeyCode=code,modifiers,text });
        await Call("Input.dispatchKeyEvent",new { type="keyUp",key=name,windowsVirtualKeyCode=code,modifiers });
    }
}
