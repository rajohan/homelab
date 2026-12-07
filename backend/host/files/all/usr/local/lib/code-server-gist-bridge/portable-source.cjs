// Exact approved Gist portable files only; never history/login/sync metadata.
const GIST='e85723cb69a0ba6def63e56e76668c43';
function parseJsonc(text){
 let clean='',string=false,escaped=false;
 for(let i=0;i<text.length;i++){
  const c=text[i],n=text[i+1];
  if(string){clean+=c;if(escaped)escaped=false;else if(c==='\\')escaped=true;else if(c==='"')string=false;continue;}
  if(c==='"'){string=true;clean+=c;continue;}
  if(c==='/'&&n==='/'){while(i<text.length&&text[i]!=='\n')i++;clean+='\n';continue;}
  if(c==='/'&&n==='*'){const end=text.indexOf('*/',i+2);if(end<0)throw Error('Unterminated JSONC comment');clean+=' ';i=end+1;continue;}
  if(c===','){let j=i+1;while(/\s/.test(text[j]||'')&&j<text.length)j++;if(text[j]===']'||text[j]==='}')continue;}
  clean+=c;
 }
 if(string)throw Error('Unterminated JSONC string');
 // A second pass handles a trailing comma followed by a removed comment.
 let result='';string=false;escaped=false;
 for(let i=0;i<clean.length;i++){
  const c=clean[i];if(string){result+=c;if(escaped)escaped=false;else if(c==='\\')escaped=true;else if(c==='"')string=false;continue;}
  if(c==='"'){string=true;result+=c;continue;}
  if(c===','){let j=i+1;while(j<clean.length&&/\s/.test(clean[j]))j++;if(clean[j]===']'||clean[j]==='}')continue;}
  result+=c;
 }
 return JSON.parse(result.replace(/^\uFEFF/,''));
}
async function portableSource(){
 const r=await fetch('https://api.github.com/gists/'+GIST,{headers:{'User-Agent':'homelab-portable-import','Accept':'application/vnd.github+json'},redirect:'error',signal:AbortSignal.timeout(15000)});
 if(!r.ok)throw Error('Approved Gist unavailable HTTP'+r.status);
 const d=await r.json();if(d.id!==GIST)throw Error('Unexpected Gist');
 const output={};for(const n of ['settings.json','extensions.json']){
  const f=d.files?.[n];if(!f||f.truncated||f.size>1000000||typeof f.content!=='string')throw Error('Portable Gist file missing/oversized/truncated');
  output[n]=parseJsonc(f.content);
 }
 return output;
}
module.exports={portableSource,parseJsonc};
if(require.main===module)portableSource().then(d=>console.log(JSON.stringify({setting_keys:Object.keys(d['settings.json']),extensions:d['extensions.json'].map(e=>({id:e.identifier?.id||e.id||((e.publisher?.name||e.publisher)+'.'+e.name),version:e.version,property_names:Object.keys(e)}))},null,2))).catch(()=>{console.error('Portable source review failed; values suppressed');process.exitCode=1;});
