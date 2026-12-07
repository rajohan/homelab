'use strict';
// Windows is authoritative only for reviewed portable keys. Never writes GitHub.
const fs=require('node:fs'),path=require('node:path'),os=require('node:os'),crypto=require('node:crypto'),cp=require('node:child_process');
const {parseJsonc}=require('../portable-source.cjs');
const {ALLOWED_SETTINGS,ALLOWED_EXTENSIONS}=require('../portable-plan.cjs');
const GIST='e85723cb69a0ba6def63e56e76668c43',OWNER='rajohan';
const ROOT='/srv/appdata/code-server/.local/share/code-server';
const SETTINGS=ROOT+'/User/settings.json',EXTENSIONS=ROOT+'/extensions';
const STATE='/srv/appdata/code-server/.local/state/gist-settings-bridge';
const CONFIG='/etc/code-server/gist-bridge.json';
const STATIC=new Set(['fabiospampinato.vscode-monokai-night','mrmlnc.vscode-json5']);
const FILES=['settings.json','extensions.json'];
const sha=b=>crypto.createHash('sha256').update(b).digest('hex');
const ensure=(ok,message)=>{if(!ok)throw Error(message);};
const isObject=v=>v!==null&&typeof v==='object'&&!Array.isArray(v);

function rawUrl(name){
 ensure(FILES.includes(name),'Unapproved source filename');
 return `https://gist.githubusercontent.com/${OWNER}/${GIST}/raw/${name}`;
}
function approvedRawUrl(value,name){
 try{const u=new URL(value);return u.protocol==='https:'&&u.hostname==='gist.githubusercontent.com'&&!u.username&&!u.password&&!u.port&&!u.search&&!u.hash&&new RegExp(`^/${OWNER}/${GIST}/raw/(?:[a-f0-9]{40}/)?${name.replace('.','\\.')}$`).test(u.pathname);}catch{return false;}
}
async function textGet(url,allowed,fetcher=fetch){
 for(let hop=0;hop<4;hop++){
  ensure(allowed(url),'Unexpected download location');
  const r=await fetcher(url,{method:'GET',headers:{'User-Agent':'homelab-portable-gist-reader','Cache-Control':'no-cache'},redirect:'manual',signal:AbortSignal.timeout(15000)});
  if([301,302,303,307,308].includes(r.status)){url=new URL(r.headers.get('location'),url).href;continue;}
  ensure(r.status===200,'Approved source unavailable');
  ensure(Number(r.headers.get('content-length')||0)<=1000000,'Source exceeds limit');
  let chunks=[],count=0;
  for await(const chunk of r.body){count+=chunk.length;ensure(count<=1000000,'Source exceeds limit');chunks.push(chunk);}
  return Buffer.concat(chunks).toString('utf8');
 }
 throw Error('Too many redirects');
}
async function source(fetcher=fetch){
 const first={},second={};
 for(const name of FILES)first[name]=await textGet(rawUrl(name),u=>approvedRawUrl(u,name),fetcher);
 for(const name of FILES)second[name]=await textGet(rawUrl(name),u=>approvedRawUrl(u,name),fetcher);
 ensure(FILES.every(n=>sha(first[n])===sha(second[n])),'Source changed during sample; defer to next run');
 return {settings:parseJsonc(first['settings.json']),extensions:parseJsonc(first['extensions.json']),digests:Object.fromEntries(FILES.map(n=>[n,sha(first[n])]))};
}
function portable(input){
 ensure(isObject(input),'Settings must be an object');
 const selected=Object.create(null);let ignored=0;
 for(const [key,value] of Object.entries(input)){
  if(!ALLOWED_SETTINGS.has(key)){ignored++;continue;}
  const text=JSON.stringify(value);
  ensure(text.length<=65536&&!/[A-Za-z]:[\\/]|https?:\/\/[^/@\s]+:[^/@\s]+@|-----BEGIN .*PRIVATE KEY-----|gh[pousr]_[A-Za-z0-9]{20,}/.test(text),'Portable value requires private review');
  if(key==='editor.defaultFormatter')ensure(value===null||ALLOWED_EXTENSIONS.has(value),'Unreviewed default formatter');
  selected[key]=value;
 }
 ensure(Object.keys(selected).length>0,'Empty portable source rejected');
 return {selected,ignored};
}
function extensionPlan(input,installed){
 ensure(Array.isArray(input)&&input.length<=300,'Invalid extension list');
 const wanted={},pending=[],ignored=[];
 for(const item of input){
  ensure(isObject(item)&&typeof item.id==='string'&&typeof item.version==='string','Invalid extension record');
  const id=item.id.toLowerCase();
  if(!ALLOWED_EXTENSIONS.has(id)){ignored.push(id);continue;}
  ensure(!Object.hasOwn(wanted,id)&&/^\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?$/.test(item.version),'Duplicate or invalid extension version');
  wanted[id]=item.version;
  if(installed[id]!==item.version)pending.push({id,version:item.version,manual:STATIC.has(id)});
 }
 return {wanted,pending,ignored};
}
function merge(current,upstream,previousKeys){
 ensure(isObject(current)&&Array.isArray(previousKeys)&&previousKeys.every(k=>ALLOWED_SETTINGS.has(k)),'Invalid current state');
 const result={...current};let changed=0,removed=0;
 for(const key of previousKeys)if(!Object.hasOwn(upstream,key)&&Object.hasOwn(result,key)){delete result[key];removed++;}
 for(const [key,value] of Object.entries(upstream)){
  ensure(ALLOWED_SETTINGS.has(key),'Unapproved managed key');
  if(JSON.stringify(result[key])!==JSON.stringify(value))changed++;
  Object.defineProperty(result,key,{value,writable:true,configurable:true,enumerable:true});
 }
 return {result,changed,removed};
}
function safe(p,directory=false,owner=process.getuid()){
 const absolute=path.resolve(p);let cursor='/';
 for(const component of absolute.slice(1).split('/')){cursor=path.join(cursor,component);ensure(!fs.lstatSync(cursor).isSymbolicLink(),'Symbolic path refused');}
 const s=fs.lstatSync(p);ensure(directory?s.isDirectory():s.isFile(),'Unexpected file type');
 ensure(s.uid===owner,'Unexpected owner');return s;
}
function readSettings(){const s=safe(SETTINGS);ensure(s.size<=1000000,'Local settings too large');const bytes=fs.readFileSync(SETTINGS);return {s,bytes,value:parseJsonc(bytes.toString('utf8'))};}
function atomic(p,bytes,mode){
 const parent=path.dirname(p);safe(parent,true);
 const temp=path.join(parent,'.gist-bridge-'+crypto.randomBytes(12).toString('hex'));
 let fd=fs.openSync(temp,fs.constants.O_WRONLY|fs.constants.O_CREAT|fs.constants.O_EXCL|fs.constants.O_NOFOLLOW,mode);
 try{fs.fchmodSync(fd,mode);fs.writeFileSync(fd,bytes);fs.fsyncSync(fd);fs.closeSync(fd);fd=null;fs.renameSync(temp,p);const d=fs.openSync(parent,fs.constants.O_RDONLY);try{fs.fsyncSync(d);}finally{fs.closeSync(d);}}
 finally{if(fd!==null)fs.closeSync(fd);if(fs.existsSync(temp))fs.unlinkSync(temp);}
}
function inventory(){
 safe(EXTENSIONS,true);const file=path.join(EXTENSIONS,'extensions.json');
 const s=safe(file);ensure(s.size<=1000000,'Extension index too large');
 return inventoryFromList(JSON.parse(fs.readFileSync(file,'utf8')));
}
function inventoryFromList(entries){
 ensure(Array.isArray(entries)&&entries.length<=300,'Invalid active extension index');
 const found={};
 for(const p of entries){ensure(typeof p.identifier?.id==='string'&&typeof p.version==='string','Invalid installed extension metadata');const id=p.identifier.id.toLowerCase();if(ALLOWED_EXTENSIONS.has(id)){ensure(!Object.hasOwn(found,id),'Duplicate active extension');found[id]=p.version;}}
 return found;
}
async function registryCheck(item,fetcher=fetch){
 ensure(ALLOWED_EXTENSIONS.has(item.id)&&!STATIC.has(item.id),'Unapproved automatic extension');
 ensure(/^\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?$/.test(item.version),'Invalid registry version');
 const [ns,name]=item.id.split('.'),url=`https://open-vsx.org/api/${ns}/${name}/${item.version}`;
 const d=JSON.parse(await textGet(url,u=>u===url,fetcher));
 ensure(d.namespace?.toLowerCase()===ns&&d.name?.toLowerCase()===name&&d.version===item.version&&!d.error,'Registry identity mismatch');
 ensure(!d.targetPlatform||['universal','linux-x64'].includes(d.targetPlatform),'Non-Linux extension refused');
 ensure((d.extensionDependencies||[]).every(x=>ALLOWED_EXTENSIONS.has(x.toLowerCase()))&&(d.extensionPack||[]).every(x=>ALLOWED_EXTENSIONS.has(x.toLowerCase())),'New transitive extension requires review');
 return true;
}
function install(item){
 const r=cp.spawnSync('/usr/bin/code-server',['--config','/etc/code-server/config.yaml','--user-data-dir',ROOT,'--extensions-dir',EXTENSIONS,'--install-extension',item.id+'@'+item.version,'--force'],
  {env:{PATH:'/usr/local/bin:/usr/bin:/bin',HOME:'/srv/appdata/code-server',LANG:'C.UTF-8'},encoding:'utf8',timeout:120000,maxBuffer:1000000});
 ensure(r.status===0&&inventory()[item.id]===item.version,'Native extension operation failed; output suppressed');
}
async function syncExtensions(pending,enabled,check=registryCheck,apply=install){
 let updated=0,failed=0;
 if(enabled)for(const item of pending.filter(x=>!x.manual).slice(0,2)){
  try{await check(item);await apply(item);updated++;}catch{failed++;}
 }
 return {updated,failed,pending:pending.length-updated};
}
async function main(args){
 ensure(['check','initialize','apply'].includes(args[0]),'Use check, initialize --expected-sha256 HASH, or apply');
 ensure(process.platform==='linux'&&process.getuid()!==0&&os.hostname().split('.')[0]==='main','Run only as unprivileged code-server on Main');
 const uid=Number(cp.execFileSync('/usr/bin/id',['-u','code-server'],{encoding:'utf8'}).trim());ensure(process.getuid()===uid,'Wrong service account');
 const cfgStat=safe(CONFIG,false,0);ensure(!(cfgStat.mode&0o022),'Config is writable outside root');
 const cfg=JSON.parse(fs.readFileSync(CONFIG,'utf8'));
 ensure(cfg.version===1&&cfg.gist===GIST&&cfg.owner===OWNER&&typeof cfg.updateReviewedExtensions==='boolean'&&Object.keys(cfg).length===4,'Unexpected bridge policy');
 safe(STATE,true);ensure(!(fs.statSync(STATE).mode&0o077),'State directory must be private');
 const snapshot=await source(),filtered=portable(snapshot.settings),before=readSettings();
 const stateFile=path.join(STATE,'state.json');let state;
 if(args[0]==='initialize'){
  ensure(args.length===3&&args[1]==='--expected-sha256'&&/^[a-f0-9]{64}$/.test(args[2])&&sha(before.bytes)===args[2],'Exact reviewed post-import hash required');
  ensure(!fs.existsSync(stateFile),'Existing state not adopted');
  state={version:1,gist:GIST,managedKeys:Object.keys(filtered.selected),sourceDigests:snapshot.digests};
  atomic(stateFile,Buffer.from(JSON.stringify(state,null,2)+'\n'),0o600);
  console.log(JSON.stringify({initialized:true,managed_keys:state.managedKeys.length,settings_unchanged:true}));return;
 }
 safe(stateFile);state=JSON.parse(fs.readFileSync(stateFile,'utf8'));ensure(state.version===1&&state.gist===GIST,'Unknown bridge state');
 const settings=merge(before.value,filtered.selected,state.managedKeys),extensions=extensionPlan(snapshot.extensions,inventory());
 if(args[0]==='check'){
  console.log(JSON.stringify({mode:'check',changed_portable_keys:settings.changed,removed_managed_keys:settings.removed,ignored_settings:filtered.ignored,pending_extensions:extensions.pending.length,ignored_extensions:extensions.ignored.length}));return;
 }
 // Only known registry-backed IDs may be updated. Never uninstall other extensions.
 const extResult=await syncExtensions(extensions.pending,cfg.updateReviewedExtensions);
 const after=readSettings();ensure(sha(after.bytes)===sha(before.bytes)&&after.s.ino===before.s.ino,'Concurrent local settings write; defer');
 if(settings.changed||settings.removed)atomic(SETTINGS,Buffer.from(JSON.stringify(settings.result,null,2)+'\n'),before.s.mode&0o777);
 state={version:1,gist:GIST,managedKeys:Object.keys(filtered.selected),sourceDigests:snapshot.digests,lastSuccess:Math.floor(Date.now()/1000)};
 atomic(stateFile,Buffer.from(JSON.stringify(state,null,2)+'\n'),0o600);
 console.log(JSON.stringify({mode:'apply',changed_portable_keys:settings.changed,removed_managed_keys:settings.removed,extensions_updated:extResult.updated,extensions_failed_or_unavailable:extResult.failed,extensions_pending:extResult.pending,static_extensions_pending_review:extensions.pending.filter(x=>x.manual).length,github_writes:0}));
}
module.exports={rawUrl,approvedRawUrl,textGet,source,portable,extensionPlan,merge,registryCheck,inventoryFromList,syncExtensions,main};
if(require.main===module)main(process.argv.slice(2)).catch(()=>{console.error('Portable Gist bridge stopped safely; inspect status privately. Source/settings values suppressed.');process.exitCode=1;});
