const {portableSource}=require('./portable-source.cjs');
const EXCLUDED_SETTINGS=new Set(['remote.SSH.path','remote.SSH.remotePlatform','remote.SSH.useLocalServer','settingsSync.ignoredSettings','settingsSync.ignoredExtensions','github.copilot.nextEditSuggestions.enabled']);
const ALLOWED_SETTINGS=new Set(['workbench.iconTheme','workbench.colorTheme','editor.fontLigatures','editor.fontFamily','editor.fontSize','editor.lineHeight','editor.rulers','editor.defaultFormatter','editor.formatOnSave','editor.codeActionsOnSave','oxc.fixKind','oxc.lint.run','oxc.typeAware','oxc.unusedDisableDirectives','editor.detectIndentation','editor.insertSpaces','editor.tabSize','files.eol','material-icon-theme.activeIconPack','cSpell.userWords','reactSnippets.settings.importReactOnTop','explorer.fileNesting.patterns','tailwindCSS.classAttributes','tailwindCSS.classFunctions','chat.viewSessions.orientation','terminal.integrated.initialHint','files.associations','cSpell.language']);
const ALLOWED_EXTENSIONS=new Set(['bradlc.vscode-tailwindcss','christian-kohler.npm-intellisense','codeandstuff.package-json-upgrade','dsznajder.es7-react-js-snippets','editorconfig.editorconfig','fabiospampinato.vscode-monokai-night','formulahendry.auto-rename-tag','mrmlnc.vscode-json5','ms-vscode.hexeditor','naumovs.color-highlight','oderwat.indent-rainbow','oxc.oxc-vscode','pkief.material-icon-theme','qwtel.sqlite-viewer','streetsidesoftware.code-spell-checker','wix.vscode-import-cost','xabikos.javascriptsnippets']);
async function plan(){
 const source=await portableSource(),settings={};
 for(const [k,v] of Object.entries(source['settings.json'])){
  if(EXCLUDED_SETTINGS.has(k))continue;
  if(!ALLOWED_SETTINGS.has(k))throw Error('Unexpected setting key; review required');
  const serialized=JSON.stringify(v);
  if(/[A-Za-z]:[\\/]|https?:\/\/[^/@\s]+:[^/@\s]+@/.test(serialized))throw Error('Selected value includes machine path or URL credential; review privately');
  settings[k]=v;
 }
 const extensions=source['extensions.json'].filter(e=>ALLOWED_EXTENSIONS.has(e.id.toLowerCase()));
 if(extensions.length!==17)throw Error('Expected reviewed portable extension inventory');
 const available=[];for(let i=0;i<extensions.length;i+=4){
  available.push(...await Promise.all(extensions.slice(i,i+4).map(async e=>{
   const [namespace,name]=e.id.split('.');
   const r=await fetch('https://open-vsx.org/api/'+namespace+'/'+name+'/'+e.version,{redirect:'error',signal:AbortSignal.timeout(15000)});
   if(!r.ok)return{id:e.id,version:e.version,available:false,http:r.status};
   const d=await r.json();
   return{id:e.id,version:e.version,available:!d.error,namespace:d.namespace,name:d.name,targetPlatform:d.targetPlatform||'universal',engines:d.engines,dependencies:d.extensionDependencies||[],extensionPack:d.extensionPack||[],manifest:d.files?.manifest};
  })));
 }
 return{settings,available,excluded_settings:[...EXCLUDED_SETTINGS],excluded_extensions:source['extensions.json'].filter(e=>!ALLOWED_EXTENSIONS.has(e.id.toLowerCase())).map(e=>e.id)};
}
module.exports={plan,ALLOWED_SETTINGS,ALLOWED_EXTENSIONS};
if(require.main===module)plan().then(p=>console.log(JSON.stringify({...p,settings:Object.keys(p.settings)},null,2))).catch(e=>{console.error('Portable plan failed:',e.message);process.exitCode=1;});
