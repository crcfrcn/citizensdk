import {fileURLToPath} from 'node:url';
import {platformDetails,chainRepository} from './config.mjs';
// SDK自有自动化与公开消费入口；四个平台独立交付。
import {spawn,spawnSync,execFileSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {copyFileSync,cpSync,existsSync,lstatSync,mkdirSync,readFileSync,readdirSync,readlinkSync,realpathSync,rmdirSync,rmSync,symlinkSync,utimesSync,writeFileSync,mkdtempSync,renameSync,appendFileSync} from 'node:fs';
import {basename,dirname,isAbsolute,join,relative,resolve,sep,win32} from 'node:path';
const root=resolve(process.cwd());
const controller=new AbortController();
const framework='darwin/CitizenSDK.xcframework/macos-arm64/CitizenSDK.framework/';
const frameworkLinks={'Versions/Current':'A',Headers:'Versions/Current/Headers',Modules:'Versions/Current/Modules',Resources:'Versions/Current/Resources',CitizenSDK:'Versions/Current/CitizenSDK'};

export function claimCache(work){
 const base=join(root,'target/cache'),lock=join(base,'lock');let owned=false;
 try{mkdirSync(base,{recursive:true});if(realpathSync(base)!==base)throw Error('缓存经过链接');mkdirSync(lock);owned=true;const cargo=join(base,'rust');mkdirSync(cargo,{recursive:true});if(realpathSync(cargo)!==cargo)throw Error('缓存经过链接');return {cargo,project:join(base,'project'),release(){rmdirSync(lock);}};}
 catch{if(owned)rmdirSync(lock);return {cargo:join(work,'rust'),release(){}};}
}

export async function waitGroup(pid,{env={},attempts=50,inspect=spawnSync,pause=ms=>new Promise(resolve=>setTimeout(resolve,ms))}={}){
 const unresolved=(reason,cause)=>Object.assign(new Error('工具后代退出尚未确认，保留现场：'+reason,{cause}),{keepWork:true});
 if(!Number.isSafeInteger(pid)||pid<=1||pid>2147483647||!Number.isSafeInteger(attempts)||attempts<0||attempts>50)throw unresolved('进程组身份或等待边界无效');
 for(let attempt=0;attempt<=attempts;attempt++){
  let result;try{result=inspect('ps',['-A','-o','pgid=','-o','stat='],{env,encoding:'utf8',maxBuffer:16*1024**2});}catch(error){throw unresolved('进程表读取失败',error);}
  if(result?.error||result?.status!==0||result?.signal||typeof result?.stdout!=='string'||result.stdout.length>16*1024**2)throw unresolved('进程表读取失败',result?.error);
  const rows=result.stdout.trim().split(/\r?\n/u);let active=false;
  if(!rows[0])throw unresolved('进程表为空');
  for(const row of rows){
   const match=/^\s*(\d+)\s+([A-Za-z?][A-Za-z0-9<>+_-]*)\s*$/u.exec(row),group=match?Number(match[1]):NaN;
   if(!match||!Number.isSafeInteger(group)||group>2147483647)throw unresolved('进程表格式无效');
   // Z已不能运行或写入；未知修饰符仍按活动成员处理，不能抢先清场。 / A Z-state process can no longer run or write; treat unknown modifiers as active members rather than cleaning up prematurely.
   if(group===pid&&!/^Z[<NLsl+]*$/u.test(match[2]))active=true;
  }
  if(!active)return;
  if(attempt===attempts)throw unresolved('仍有活动或未知状态成员');
  try{await pause(100);}catch(error){throw unresolved('等待被中断',error);}
 }
}

export async function run(command,args,{cwd=root,env={},capture=false,signal:taskSignal=controller.signal,trim=true}={}){
 taskSignal.throwIfAborted();let batch=false;
 if(process.platform==='win32'&&/\.(?:bat|cmd)$/iu.test(command)){if([command,...args].some(value=>/["%!^&|<>\r\n]/u.test(value)))throw Error('Windows工具参数含Shell控制字符');args=['/d','/s','/c','\"'+[command,...args].map(value=>'\"'+value+'\"').join(' ')+'\"'];command=process.env.COMSPEC||'cmd.exe';batch=true;}
 const environment={...process.env,...env};delete environment.GH_TOKEN;delete environment.GITHUB_TOKEN;
 // Git Bash会把自己的link.exe放到PATH前端；本产品始终使用官方MSVC目录和链接器。 / Git Bash puts its own link.exe at the front of PATH; this product always uses the official MSVC directory and linker.
 if(process.platform==='win32')environment.MSBUILDDISABLENODEREUSE='1';
 if(process.platform==='win32'&&process.env.CITIZENSDK_MSVC_BIN){const path=Object.entries(environment).find(([key])=>key.toLowerCase()==='path')?.[1]||'';for(const key of Object.keys(environment))if(key.toLowerCase()==='path')delete environment[key];environment.PATH=process.env.CITIZENSDK_MSVC_BIN+';'+path;}

 return new Promise((ok,fail)=>{
  const child=spawn(command,args,{cwd,env:environment,windowsVerbatimArguments:batch,detached:process.platform!=='win32',stdio:['ignore',capture?'pipe':process.stderr,process.stderr]});let output='',error,timer,stopping;
  const kill=signal=>{try{if(process.platform==='win32'){stopping??=new Promise(resolve=>{const stop=spawn('taskkill',['/PID',String(child.pid),'/T','/F'],{stdio:'ignore'});stop.once('error',()=>resolve(false));stop.once('close',code=>resolve(code===0));});}else process.kill(-child.pid,signal);}catch{}};
  const stop=()=>{kill('SIGTERM');timer=setTimeout(()=>kill('SIGKILL'),2000);};taskSignal.addEventListener('abort',stop,{once:true});
  child.stdout?.on('data',bytes=>{output+=bytes;if(output.length>16*1024**2){error=Error('工具结果超限');stop();}});child.once('error',value=>{error=value;});
  child.once('close',async(code,signal)=>{taskSignal.removeEventListener('abort',stop);
   if(stopping&&!await stopping){clearTimeout(timer);const failure=Error('Windows进程树退出尚未确认，保留现场');failure.keepWork=true;return fail(failure);}
   if(taskSignal.aborted&&process.platform!=='win32')await new Promise(resolve=>setTimeout(resolve,2100));
   clearTimeout(timer);
   if(process.platform!=='win32'&&child.pid){
    // 正常收尾仍最多等50次100ms；取消保留原2100ms后只核对一次的上限。 / Normal completion still waits at most 50 times for 100ms each; cancellation retains the original 2100ms delay followed by a single check.
    try{await waitGroup(child.pid,{env:environment,attempts:taskSignal.aborted?0:50});}catch(value){return fail(value);}
   }
   error||code!==0||signal||taskSignal.aborted?fail(error||Error(basename(command)+'执行失败')):ok(trim?output.trim():output);
  });
 });
}

export function createFlutterSourceView(source,output){
 if(realpathSync(source)!==source||resolve(output)!==output||source===output||output.startsWith(source+sep)&&!output.startsWith(join(source,'target')+sep)||existsSync(output))throw Error('SDK工程输入输出无效');
 mkdirSync(output,{recursive:true});
 const excluded=new Set(['.git','target','build','.dart_tool','.gradle','node_modules','Pods','.DS_Store']);
 function visit(at){for(const name of readdirSync(at)){if(excluded.has(name))continue;const from=join(at,name),entry=relative(source,from),to=join(output,entry),info=lstatSync(from);
  if(info.isDirectory()){mkdirSync(to,{recursive:true});visit(from);}else if(info.isFile()){copyFileSync(from,to);utimesSync(to,info.atime,info.mtime);}
  else if(info.isSymbolicLink()){
   // SDK组包只允许Apple标准Framework的五个内部相对链接，禁止借包内路径访问外部文件。 / SDK packaging permits only the five internal relative links of a standard Apple Framework; package paths must never access files outside the package.
   const frame=framework,path=entry.split(sep).join('/'),links=frameworkLinks;
   const target=realpathSync(from);if(!path.startsWith(frame)||links[path.slice(frame.length)]!==readlinkSync(from)||!target.startsWith(join(source,frame,'Versions/A')+sep)&&target!==join(source,frame,'Versions/A'))throw Error('SDK源码链接越界');symlinkSync(readlinkSync(from),to,lstatSync(target).isDirectory()?'dir':'file');
  }else throw Error('SDK源码输入禁止特殊文件');
 }}visit(source);
 return output;
}

export async function flutterChecks(output,label,{env={},testEnv=env,runImpl=run}={}){
 const cache=readFileSync(join(output,'CMakeCache.txt'),'utf8').split(/\r?\n/u);
 const [cmake,ctest]=['CMAKE_COMMAND','CMAKE_CTEST_COMMAND'].map(name=>{
  const rows=cache.filter(line=>line.startsWith(name+':')),prefix=name+':INTERNAL=';
  if(rows.length!==1||!rows[0].startsWith(prefix))throw Error('Flutter工程工具记录无效：'+name);
  const file=rows[0].slice(prefix.length);
  if(!isAbsolute(file)||!existsSync(file)||!lstatSync(file).isFile())throw Error('Flutter工程工具路径无效：'+name);
  return file;
 });
 await runImpl(cmake,['--build',output,'--config','Release','--target','citizensdk_flutter_test','--parallel'],{env});
 await runImpl(ctest,['--test-dir',output,'-C','Release','-L',label,'--no-tests=error','--output-on-failure'],{env:testEnv});
}

export function setVersion(project,version){
 const pub=join(project,'pubspec.yaml');writeFileSync(pub,readFileSync(pub,'utf8').replace(/^version: .+$/mu,'version: '+version));
 for(const platform of ['linux','windows']){const file=join(project,platform,'CMakeLists.txt');writeFileSync(file,readFileSync(file,'utf8').replace(/project\(CitizenSDKHost VERSION [0-9.]+/u,'project(CitizenSDKHost VERSION '+version));}
 for(const name of ['android/build.gradle','darwin/citizen_sdk.podspec']){const file=join(project,name);writeFileSync(file,readFileSync(file,'utf8').replace(/(version\s*=\s*)'[^']+'/u,"$1'"+version+"'"));}
}

export function sqliteLinkEnv(env,archive,platform=process.platform){
 if(platform!=='win32')return env;
 if(typeof archive!=='string'||!win32.isAbsolute(archive)||win32.basename(archive).toLowerCase()!=='sqlite3.lib')throw Error('Windows测试缺少声明的SQLite静态库');
 return {...env,LIB:win32.dirname(archive)+';'+(env.LIB??process.env.LIB??'')};
}

export function testOptions(args){
 const values=[...args],target=values[0]&&!values[0].startsWith('--')?values.shift():undefined;
 if(target&&!['Android','iOS','macOS','LinuxARM','Windows'].includes(target))throw Error('未知测试平台');
 const options={test:true,target};
 while(values.length){const flag=values.shift();if(flag==='--performance'&&!options.performance)options.performance=true;
  else if(flag==='--compile'&&!options.compile)options.compile=true;
  else if(flag==='--hardware'&&!options.hardware)options.hardware=true;
  else if(['--device','--simulator'].includes(flag)){
   const key=flag==='--device'?'testDevice':'simulator',value=values.shift();
   if(options[key]||!value||value.startsWith('-')||!/^[-A-Za-z0-9.:_]+$/u.test(value))throw Error('测试设备标识无效');options[key]=value;
  }else throw Error('未知或重复测试参数：'+flag);
 }
 if(options.compile&&(target!=='Android'||options.hardware||options.testDevice||options.simulator))throw Error('只编译不能指定设备、硬件组或其它平台');
 if(options.hardware&&(!target||target==='macOS'||options.simulator))throw Error('硬件组必须使用真实宿主');
 if(target!=='Android'&&target!=='iOS'&&options.testDevice)throw Error('测试平台不接受设备参数');
 if(target==='Android'?(!options.compile&&!options.testDevice)||options.simulator:false)throw Error('Android测试必须显式选择--device');
 if(target==='iOS'?options.hardware?!options.testDevice:!options.simulator||options.testDevice:options.simulator)throw Error('iOS测试必须显式选择--simulator');
 return options;
}

export function testReport(documents){
 if(!documents.length)throw Error('测试报告缺失');const result={passed:0,failed:0,skipped:0};
 for(const xml of documents){
  if(typeof xml!=='string')throw Error('测试报告不完整');
  // 只读JUnit的元素结构与计数；拒绝DTD、重复属性及残缺XML，不执行实体或外部引用。 / Read only JUnit element structure and counts; reject DTDs, duplicate attributes, and incomplete XML, without processing entities or external references.
  const stack=[];let offset=0,roots=0;
  const count=(counts,kind)=>{counts[kind]++;counts.tests++;};
  const tokens=/<!--[\s\S]*?-->|<!\[CDATA\[[\s\S]*?\]\]>|<\?[\s\S]*?\?>|<\/?[A-Za-z_][^<>]*>|[^<]+/gu;
  for(const token of xml.matchAll(tokens)){
   if(token.index!==offset)throw Error('测试报告XML不完整');offset+=token[0].length;const text=token[0];
   if(text.startsWith('<?')||text.startsWith('<!--'))continue;
   if(text.startsWith('<![CDATA[')){if(!stack.length)throw Error('测试报告XML结构无效');continue;}
   if(!text.startsWith('<')){if(!stack.length&&text.trim())throw Error('测试报告XML结构无效');continue;}
   const close=/^<\/([A-Za-z_][\w:.-]*)\s*>$/u.exec(text);
   if(close){const node=stack.pop();if(!node||node.name!==close[1])throw Error('测试报告XML标签不匹配');finish(node);continue;}
   const tag=/^<([A-Za-z_][\w:.-]*)([\s\S]*?)(\/?)>$/u.exec(text);if(!tag)throw Error('测试报告XML标签无效');
   const attrs={};let tail=tag[2];while(tail.trim()){
    const attribute=/^\s+([A-Za-z_][\w:.-]*)\s*=\s*(?:"([^"<]*)"|'([^'<]*)')/u.exec(tail);
    if(!attribute||Object.hasOwn(attrs,attribute[1]))throw Error('测试报告XML属性无效');attrs[attribute[1]]=attribute[2]??attribute[3];tail=tail.slice(attribute[0].length);
   }
   const name=tag[1],parent=stack.at(-1),suite=name==='testsuite'||name==='testsuites';
   if(!parent){if(!suite||++roots!==1)throw Error('测试报告根元素无效');}
   if(suite&&parent&&!parent.suite||name==='testcase'&&!parent?.suite)throw Error('测试报告用例归属无效');
   const node={name,attrs,suite,counts:{tests:0,passed:0,failed:0,skipped:0,failures:0,errors:0},failure:false,error:false,skip:false};
   const entry=[...stack].reverse().find(value=>value.name==='testcase');
   if(['failure','error','skipped'].includes(name)&&!entry)throw Error('测试报告错误节点无用例归属');
   if(entry){if(name==='failure')entry.failure=true;if(name==='error')entry.error=true;if(name==='skipped')entry.skip=true;}
   if(tag[3])finish(node);else stack.push(node);
  }
  if(offset!==xml.length||stack.length||roots!==1)throw Error('测试报告XML不完整');
  function finish(node){
   if(node.name==='testcase'){
    const kind=node.failure||node.error?'failed':node.skip||['notrun','disabled'].includes(node.attrs.status)?'skipped':'passed';result[kind]++;
    for(const suite of stack.filter(value=>value.suite)){count(suite.counts,kind);if(node.failure)suite.counts.failures++;if(node.error)suite.counts.errors++;}
   }
   if(node.suite&&!stack.length&&!node.counts.tests)throw Error('测试报告没有用例');
   if(node.suite)for(const key of ['tests','failures','errors','skipped'])if(Object.hasOwn(node.attrs,key)&&(!/^\d+$/u.test(node.attrs[key])||Number(node.attrs[key])!==node.counts[key]))throw Error('测试报告套件计数不符：'+key);
  }
 }
 if(result.failed||!result.passed)throw Error('测试未通过：'+JSON.stringify(result));return result;
}

export function instrumentationReport(output){
 if(!/^INSTRUMENTATION_CODE: -1\s*$/mu.test(output)||/INSTRUMENTATION_(?:FAILED|ABORTED):|INSTRUMENTATION_RESULT: shortMsg=/u.test(output))throw Error('Android instrumentation未正常结束');
 const totals=[...output.matchAll(/^INSTRUMENTATION_STATUS: numtests=(\d+)\s*$/gmu)].map(value=>Number(value[1])),codes=[...output.matchAll(/^INSTRUMENTATION_STATUS_CODE: (-?\d+)\s*$/gmu)].map(value=>Number(value[1]));
 const result={passed:0,failed:0,skipped:0};
 for(const code of codes)if(code===0)result.passed++;else if(code===-1||code===-2)result.failed++;else if(code===-3||code===-4)result.skipped++;else if(code!==1)throw Error('未知Android instrumentation状态');
 if(!totals.length||totals.some(value=>value!==totals[0])||totals[0]!==result.passed+result.failed+result.skipped||!result.passed||result.failed)throw Error('Android测试数量或结果不符：'+JSON.stringify(result));
 return result;
}

export async function headerChecks(project,{env={},runImpl=run,platform=process.platform}={}){
 const include=join(project,'include');
 for(const [standard,file]of [['c11','c.c'],['c++17','cpp.cc']]){
  const source=join(project,'core/tests/abi',file);
  if(platform==='win32')await runImpl('cl',['/nologo','/Zs','/W4','/WX',standard==='c11'?'/std:c11':'/std:c++17','/I'+include,source],{cwd:project,env});
  else await runImpl(standard==='c11'?'cc':'c++',['-std='+standard,'-fsyntax-only','-Wall','-Wextra','-Werror','-I'+include,source],{cwd:project,env});
 }
}


export function clean({work,output,producer}){
 const base=join(root,'target/build'),receipt=join(work,'.owner.json');
 if(dirname(work)!==base||!/^sdk-[a-z0-9-]+$/iu.test(basename(work))||output!==join(work,'output')||!Number.isSafeInteger(producer)||producer<2)throw Error('SDK收尾的现场无效');
 if(!existsSync(work))return {cleaned:true};
 if(realpathSync(work)!==work)throw Error('SDK收尾禁止越过现场');
 const owned=JSON.parse(readFileSync(receipt,'utf8'));
 if(owned.output!==output||owned.producer!==producer)throw Error('SDK收尾回执不符');
 if(producer!==process.pid){
  try{process.kill(producer,0);throw Error('SDK生产者尚未退出');}catch(error){if(error.code!=='ESRCH')throw error;}
 }
 rmSync(work,{recursive:true});return {cleaned:true};
}

export async function createDesktopFlutter(project,work,env,target,installed,{runImpl=run}={}){
 const windows=target==='Windows',platform=windows?'windows':'linux';
 const sdk=createFlutterSourceView(project,join(work,'flutter-sdk'));
 cpSync(installed,join(sdk,platform),{recursive:true,verbatimSymlinks:true});
 // Flutter宿主复用本轮原生安装已交付的链规，不从SDK源码查找另一份。
 cpSync(join(installed,'share/citizensdk/chains'),join(sdk,'chains'),{recursive:true});
 setVersion(sdk,env.SDK_VERSION);
 return configureDesktopFlutter({work,windows,platform,sdk,project,env,run:runImpl});
}
export async function configureDesktopFlutter({work,windows,platform,sdk,project,env,run}){
 const runner=join(work,'flutter-consumer'),flutter=join(env.FLUTTER_ROOT,'bin',windows?'flutter.bat':'flutter');
 await run(flutter,['create','--platforms='+platform,'--project-name','citizensdk_consumer','--org','org.citizen',runner],{env});
 const language=/^  sdk: (.+)$/mu.exec(readFileSync(join(runner,'pubspec.yaml'),'utf8'))[1];
 writeFileSync(join(runner,'pubspec.yaml'),`name: citizensdk_consumer\npublish_to: none\nversion: 1.0.0+1\nenvironment:\n  sdk: ${language}\ndependencies:\n  flutter:\n    sdk: flutter\n  citizen_sdk:\n    path: ${JSON.stringify(sdk.replaceAll('\\','/'))}\nflutter:\n  uses-material-design: false\n`);
 copyFileSync(join(project,'pubspec.lock'),join(runner,'pubspec.lock'));
 return runner;
}
async function testDirectory(path){
 mkdirSync(path,{mode:0o700});
 if(process.platform!=='win32')return;
 // 测试根沿用生产 Directory 的所有者、受保护 DACL 和单一用户 ACE。 / The test root uses the same owner, protected DACL, and single-user ACE as the production Directory.
 const script=[
  '$ErrorActionPreference = "Stop"',
  '$path = $env:SDK_TEST_DIRECTORY',
  '$sid = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value',
  '$acl = Get-Acl -LiteralPath $path',
  '$acl.SetSecurityDescriptorSddlForm("O:${sid}D:P(A;;FA;;;${sid})", [System.Security.AccessControl.AccessControlSections] "Owner,Access")',
  'Set-Acl -LiteralPath $path -AclObject $acl'
 ].join('; ');
 await run('powershell.exe',['-NoProfile','-NonInteractive','-Command',script],{env:{SDK_TEST_DIRECTORY:path}});
}
async function testDesktopFlutter(project,work,env,target,installed){
 const windows=target==='Windows',platform=windows?'windows':'linux';
 const sdk=join(work,'flutter-sdk'),flutter=join(env.FLUTTER_ROOT,'bin',windows?'flutter.bat':'flutter');
 const runner=await createDesktopFlutter(project,work,env,target,installed);
 // 两平台均先创建本轮测试根，保留Windows夹具的owner/no-reparse检查。 / Both platforms first create this run's test root, preserving the Windows fixture's owner and no-reparse checks.
 const state=join(work,'flutter-state');await testDirectory(state);
 const cmake=join(runner,platform,'CMakeLists.txt'),before=readFileSync(cmake,'utf8'),marker='include(flutter/generated_plugins.cmake)';if(!before.includes(marker))throw Error('Flutter官方插件登记入口缺失');
 const settings=`set(CITIZENSDK_BUILD_TESTS ON)\nset(CITIZENSDK_TEST_WORK_DIR "${state.replaceAll('\\','/')}")\n${windows?'set(CITIZENSDK_APPLICATION_ID "org.citizensdk.flutterconsumer")\n':''}enable_testing()\n`;
 writeFileSync(cmake,before.replace(marker,settings+marker).replace('set(APPLICATION_ID "org.citizen.citizensdk_consumer")','set(APPLICATION_ID "org.citizensdk.flutterconsumer")'));
 await run(flutter,['pub','get'],{cwd:runner,env});await run(flutter,['build',platform,'--release','--no-pub','--config-only',...windows?[]:['--target-platform=linux-arm64']],{cwd:runner,env});
 // 官方assemble仍编译模板Dart入口；这里只构建插件和C++测试，不运行App。 / The official assemble target still compiles the template Dart entry point; build only the plugin and C++ tests here, without running the app.
 const output=join(runner,'build',platform,windows?'x64':'arm64',windows?'':'release');await flutterChecks(output,windows?'WindowsFlutter':'LinuxFlutter',{env,testEnv:{...env,LD_LIBRARY_PATH:windows?undefined:join(sdk,'linux/lib/LinuxARM')+':'+join(runner,'linux/flutter/ephemeral')}});
}

export function selectCc58(releases,version){
 if(!/^(0|[1-9][0-9]*)[.](0|[1-9][0-9]*)[.](0|[1-9][0-9]*)$/u.test(version))throw Error('CC58锁定版本无效');
 const candidates=releases.filter(release=>release.draft===false&&release.prerelease===false&&release.published_at
  && release.tag_name==='v'+version);
 if(candidates.length!==1)throw Error('CC58没有唯一匹配锁的正式版本');
 return {tag:candidates[0].tag_name,version};
}
export function applyDependencies(project,input=join(process.env.GITHUB_WORKSPACE,'target/dependencies')){
 const proof=JSON.parse(readFileSync(join(input,'cc58.json'),'utf8'));
 const lock=readFileSync(join(input,'Cargo.lock'));
 if(!/^[a-f0-9]{40}$/u.test(proof.commit)||createHash('sha256').update(lock).digest('hex')!==proof.lock_sha256)
  throw Error('CC58公共依赖锁不符');
 const manifest=readFileSync(join(input,'Cargo.toml'),'utf8');
 if(!manifest.includes('rev = "'+proof.commit+'"'))throw Error('CC58依赖声明不符');
 for(const name of ['Cargo.toml','Cargo.lock'])copyFileSync(join(input,name),join(project,name));
}

export async function runner([step,...args]){
 switch(step){
 case 'header': return headerChecks(process.cwd());
 case 'dependencies': return applyDependencies(args[0]);
 case 'source': return createFlutterSourceView(process.cwd(),args[0]);
 case 'test-directory': return testDirectory(args[0]);
 case 'junit': {
  const reports=readdirSync(args[0],{recursive:true}).filter(file=>file.endsWith('.xml'));
  return testReport(reports.map(file=>readFileSync(join(args[0],file),'utf8')));
 }
 case 'instrumentation': return instrumentationReport(readFileSync(args[0],'utf8'));
 case 'flutter': return testDesktopFlutter(process.cwd(),args[0],process.env,args[1],args[2]);
 default: throw Error('未知SDK Runner校验步骤');
 }
}

export const privateHeader="#pragma once\n#include \"citizensdk.h\"\n#ifdef __cplusplus\nextern \"C\" {\n#endif\nint32_t citizensdk_store_generation(const citizensdk_store_v1_t*,uint32_t,const citizensdk_host_wallet_key_ref_v1_t*,const citizensdk_host_id128_t*,uint8_t*);\nint32_t citizensdk_store_generations(const citizensdk_store_v1_t*,const citizensdk_host_wallet_key_ref_v1_t*,uint64_t,uint64_t*);\nint32_t citizensdk_store_object(const citizensdk_store_v1_t*,uint32_t,const citizensdk_host_wallet_key_ref_v1_t*,const citizensdk_host_id128_t*,const citizensdk_bytes_view_t*,const citizensdk_mutable_bytes_view_t*,uint64_t*,uint8_t*);\n#ifdef __cplusplus\n}\n#endif\n";
export const sdkName = (version,platform) => '公民SDK·'+platformDetails(platform).name+'·v'+version;
export async function verifyPackage(directory,{version,platform,sourceRun,sourceAttempt,sourceSha}) {
  if(typeof version!=='string'||version.length>64||!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/u.test(version)||version.trim()!==version)throw Error('产物版本无效');
  const name=sdkName(version,platform), zip=name+'.zip', json=name+'.json', sums=name+'.sha256';
  const expected=[zip,json,sums].sort();
  if(!lstatSync(directory).isDirectory()||JSON.stringify(readdirSync(directory).sort())!==JSON.stringify(expected))throw Error('产物文件集合无效');
  for(const file of expected)if(!lstatSync(join(directory,file)).isFile())throw Error('产物必须是普通文件');
  const digest=file=>createHash('sha256').update(readFileSync(join(directory,file))).digest('hex');
  const zipHash=digest(zip);
  if(readFileSync(join(directory,sums),'utf8')!==zipHash+'  '+zip+'\n'+digest(json)+'  '+json+'\n')throw Error('产物摘要不一致');
  const proof=JSON.parse(readFileSync(join(directory,json),'utf8'));
  if(!Number.isSafeInteger(sourceRun)||sourceRun<1||!Number.isSafeInteger(sourceAttempt)||sourceAttempt<1||!/^[a-f0-9]{40}$/u.test(sourceSha)||proof?.product_id!=='citizensdk'||proof.platform!==platform||proof.software_version!==version||proof.git_commit_sha!==sourceSha||proof.producer_run_id!==sourceRun||proof.producer_run_attempt!==sourceAttempt)throw Error('产物来源不一致');
  const dependency=proof.dependencies?.cc58;
  if(!dependency||!/^[a-f0-9]{40}$/u.test(dependency.commit)||!/^[a-f0-9]{64}$/u.test(dependency.lock_sha256)
    ||!/^(0|[1-9][0-9]*)[.](0|[1-9][0-9]*)[.](0|[1-9][0-9]*)$/u.test(dependency.version)
    ||![dependency.version,'v'+dependency.version].includes(dependency.tag))throw Error('CC58发布依赖回执无效');
  if(!Array.isArray(proof.assets)||proof.assets.length!==1||proof.assets[0]?.name!==zip||proof.assets[0]?.sha256!==zipHash)throw Error('产物清单不一致');
  return proof;
}
export function verifyComplete(project,platform){
 const details=platformDetails(platform), headers=['citizensdk.h','citizensdk_types.h','citizensdk_host.h','citizensdk_qr.h','citizensdk_dart.h'];
 const requireFiles=names=>{for(const name of names){const file=lstatSync(join(project,name));if(!file.isFile()||!file.size)throw Error('SDK产物缺失：'+name);}};
 const countries=readdirSync(join(project,'chains')).filter(name=>/^citizenchain-[a-z]{2}[.]json$/u.test(name));
 if(countries.length!==195)throw Error('完整链规数量不一致');
 for(const file of countries){const spec=JSON.parse(readFileSync(join(project,'chains',file)));if(file!=='citizenchain-'+spec.properties.countryCode.toLowerCase()+'.json'||(spec.properties.enabled&&(!spec.genesis?.runtimeGenesis?.code||!spec.genesis.runtimeGenesis.patch)))throw Error('完整链规内容缺失');}
 requireFiles([...headers.map(name=>'include/'+name),'Cargo.lock','pubspec.yaml','pubspec.lock','protocol/pubspec.yaml','protocol/lib/review.dart','protocol/lib/model.dart','lib/platform/bind.dart',...countries.map(name=>'chains/'+name)]);
 if(platform==='android'){
  const gradle=readFileSync(join(project,'android/build.gradle'),'utf8'),version=/implementation 'rustls:rustls-platform-verifier:([0-9]+\.[0-9]+\.[0-9]+)'/u.exec(gradle)?.[1];
  if(!version)throw Error('Android证书组件声明无效');
  requireFiles(['core/cpp/CMakeLists.txt','core/cpp/qr.cc','core/cpp/dart.cc','android/citizensdk.aar',...['aar','pom'].map(ext=>'android/maven/rustls/rustls-platform-verifier/'+version+'/rustls-platform-verifier-'+version+'.'+ext),'android/src/main/jniLibs/arm64-v8a/libcitizensdk.so','android/src/main/jniLibs/arm64-v8a/libcitizensdk_jni.so']);
 }else if(platform==='apple'){
  requireFiles(['darwin/CitizenSDK.xcframework/Info.plist']);
  for(const slice of ['ios-arm64','ios-arm64-simulator','macos-arm64']){
   const base='darwin/CitizenSDK.xcframework/'+slice+'/CitizenSDK.framework/'+(slice==='macos-arm64'?'Versions/A/':'');
   requireFiles([base+'CitizenSDK',...headers.filter(name=>name!=='citizensdk_host.h').map(name=>base+'Headers/'+name)]);
  }
 }else{
  const {host,name}=details;
  requireFiles(headers.map(file=>host+'/include/'+file));
  requireFiles(['CitizenSDKConfig.cmake','CitizenSDKConfigVersion.cmake','CitizenSDKTargets.cmake'].map(file=>host+'/lib/'+name+'/cmake/CitizenSDK/'+file));
  requireFiles(platform==='windows'?['windows/bin/Windows/citizensdk.dll','windows/bin/Windows/citizensdk_host.dll','windows/lib/Windows/citizensdk.dll.lib']:['linux/lib/LinuxARM/libcitizensdk.so','linux/lib/LinuxARM/libcitizensdk_host.so']);
 }
 // 手机消费者的宿主测试组件由本平台同一源码构建，不能从其它平台Release借用。
 if(['android','apple'].includes(platform))requireFiles(['testing/macos/ffi.dylib','core/tests/personal.hex']);
 // 包内可以保留公共桥接源码；禁止混入其它平台的已编译件。
 const compiled={android:'android/citizensdk.aar',apple:'darwin/CitizenSDK.xcframework',windows:'windows/bin/Windows/citizensdk.dll','linux-arm':'linux/lib/LinuxARM/libcitizensdk.so'};
 for(const [key,path]of Object.entries(compiled))if(key!==platform&&existsSync(join(project,path)))throw Error('SDK包混入其它平台产物：'+key);
}

export function verifyConsumer(project,source=process.cwd(),version,dependency,platform){
 verifyComplete(project,platform);
 const installed=readFileSync(join(project,'pubspec.yaml'),'utf8');
 const actualVersion=version??/^version: (\S+)$/mu.exec(installed)?.[1];
 if(!actualVersion||installed!==readFileSync(join(source,'pubspec.yaml'),'utf8').replace(/(  citizen_protocol:\n    path:) [^\n]+/u,'$1 protocol').replace(/^version: .+$/mu,'version: '+actualVersion))throw Error('SDK包声明与锁定源码不符');
 const lock=readFileSync(join(project,'Cargo.lock'));
 if(dependency){
  if(createHash('sha256').update(lock).digest('hex')!==dependency.lock_sha256||!lock.toString().includes('#'+dependency.commit))
   throw Error('CC58交付锁与发布回执不一致');
 }else if(!lock.equals(readFileSync(join(source,'Cargo.lock'))))throw Error('SDK交付与锁定源码接口不一致：Cargo.lock');
 const dependencyRecords=value=>value.replace(/^  citizen_protocol:\n(?: {4}.*\n)*/m,'').split(/\r?\n/).filter(row=>row.trim()).join('\n');
 if(dependencyRecords(readFileSync(join(project,'pubspec.lock'),'utf8'))!==dependencyRecords(readFileSync(join(source,'pubspec.lock'),'utf8')))throw Error('SDK交付改变其它Pub锁记录');
 const protocolEntry=readFileSync(join(project,'pubspec.lock'),'utf8').match(/^  citizen_protocol:\n(?: {4}.*\n)*/m)?.[0];
 if(!protocolEntry||!protocolEntry.includes('path: protocol')||!protocolEntry.includes('version: \"1.0.0\"'))throw Error('公共协议包锁与交付路径不符');
 for(const name of ['include/citizensdk.h','include/citizensdk_types.h','include/citizensdk_host.h','include/citizensdk_qr.h','include/citizensdk_dart.h','lib/platform/bind.dart']){
  if(!readFileSync(join(project,name)).equals(readFileSync(join(source,name))))throw Error('SDK交付与锁定源码接口不一致：'+name);
 }
 return project;
}

// 解包已经验过摘要的候选 ZIP，再核对包内布局与源码接口。 / Unpack the candidate ZIP whose digest has already been verified, then check its internal layout and source interfaces.
export function inspectArchive(archive,destination,source,version,dependency,platform){
 const inspect=(args)=>execFileSync('unzip',args,{encoding:'utf8'});
 const names=inspect(['-Z1',archive]).trimEnd().split('\n');
 if(!names.length||names.length>65536||new Set(names).size!==names.length)throw Error('SDK归档条目无效');
 const descriptions=inspect(['-Z','-l',archive]).split('\n').filter(line=>/^[dl-][rwxstST-]{9}\s/u.test(line));
 if(descriptions.length!==names.length)throw Error('SDK归档类型信息不完整');
 const prefix='output/darwin/CitizenSDK.xcframework/macos-arm64/CitizenSDK.framework/';
 const links=new Map([['Versions/Current','A'],...['Headers','Modules','Resources','CitizenSDK'].map(name=>[name,'Versions/Current/'+name])]);
 const symbolic=[];
 let total=0;
 for(const [index,name] of names.entries()){
  const parts=name.replace(/\/$/u,'').split('/');
  if(!['output','__MACOSX'].includes(parts[0])||parts.some(part=>!part||part==='.'||part==='..'||/[\s\\:\x00-\x1f<>|?*]/u.test(part)))throw Error('SDK归档路径无效');
  const row=descriptions[index];
  if(!row.endsWith(' '+name))throw Error('SDK归档条目和类型顺序不符');
  const size=Number(row.split(/\s+/u)[3]);
  if(!Number.isSafeInteger(size)||size<0||(total+=size)>8*1024**3)throw Error('SDK归档长度越界');
  if(row[0]==='l'){
   const target=name.startsWith(prefix)&&links.get(name.slice(prefix.length));
   if(!target||size>128||inspect(['-p',archive,name])!==target)throw Error('SDK归档链接越界');
   symbolic.push(name);
  }else if((row[0]==='d')!==name.endsWith('/'))throw Error('SDK归档类型不符');
 }
 if(names.some(name=>symbolic.some(link=>name.startsWith(link+'/'))))throw Error('SDK归档禁止经链接写入');
 mkdirSync(destination);
 execFileSync('unzip',['-q',archive,'-d',destination],{stdio:'inherit'});
 return verifyConsumer(join(destination,'output'),source,version,dependency,platform);
}
export async function consume({directory,platform,sourceSha,output,source=process.cwd(),version,sourceRun,sourceAttempt,signal}={}){
 signal?.throwIfAborted();
 if(!directory||!output||!isAbsolute(directory)||!isAbsolute(output)||existsSync(output)||!existsSync(dirname(output)))
  throw Error('SDK消费输入或输出无效');
 const relation=relative(directory,output);
 if(!relation||(!isAbsolute(relation)&&relation!=='..'&&!relation.startsWith('..'+(process.platform==='win32'?'\\':'/'))))
  throw Error('SDK消费输入或输出无效');
 const receipts=readdirSync(directory).filter(name=>name.endsWith('.json'));
 const receipt=receipts.length===1&&join(directory,receipts[0]);
 if(!receipt||!lstatSync(receipt).isFile()||lstatSync(receipt).size>65536)throw Error('SDK消费输入或输出无效');
 const metadata=JSON.parse(readFileSync(receipt,'utf8'));
 const proof=await verifyPackage(directory,{platform,version:version??metadata.software_version,sourceRun:sourceRun??metadata.producer_run_id,
  sourceAttempt:sourceAttempt??metadata.producer_run_attempt,sourceSha});
 signal?.throwIfAborted();
 const stage=mkdtempSync(join(dirname(output),'sdk-consume-'));
 try{
  const project=inspectArchive(join(directory,sdkName(proof.software_version,platform)+'.zip'),join(stage,'extracted'),source,proof.software_version,proof.dependencies.cc58,platform);
  signal?.throwIfAborted();
  if(existsSync(output))throw Error('SDK消费输出已存在');
  renameSync(project,output);
  return output;
 }finally{rmSync(stage,{recursive:true,force:true});}
}

// 消费方只调用本入口；不解析工作流或自行拼接SDK内部链接输入。
export function prepareTestFixture({project,platform,host=process.platform}={}){
 if(host!=='darwin')throw Error('当前SDK宿主测试组件只适用于macOS');
 if(!['android','apple'].includes(platform))throw Error('SDK手机宿主测试平台无效');
 verifyComplete(project,platform);
 return join(project,'testing/macos/ffi.dylib');
}

export function assemblePackage({source,native,output,version,platform,protocol,chains,dependency,fixture}={}){
 platformDetails(platform);
 if(!source||!native||!output||existsSync(output)||!isAbsolute(output)||!/^\d+\.\d+\.\d+$/u.test(version))throw Error('SDK装配输入无效');
 mkdirSync(output);
 for(const name of ['pubspec.yaml','pubspec.lock','Cargo.lock','LICENSE','LICENSE-MIT','lib','include'])cpSync(join(source,name),join(output,name),{recursive:true});
 // 协议已经通过本仓公开build入口装配，只接收本次同源结果。
 for(const name of ['pubspec.yaml','pubspec.lock','protocol'])cpSync(join(protocol,name),join(output,name),{recursive:true});
 cpSync(chains,join(output,'chains'),{recursive:true});
 if(dependency)cpSync(join(dependency,'Cargo.lock'),join(output,'Cargo.lock'));
 if(platform==='android'){
  cpSync(join(native,'android'),join(output,'android'),{recursive:true});
  mkdirSync(join(output,'core'),{recursive:true});cpSync(join(source,'core/cpp'),join(output,'core/cpp'),{recursive:true});
 }
 else if(platform==='apple')cpSync(join(native,'darwin'),join(output,'darwin'),{recursive:true,verbatimSymlinks:true});
 else cpSync(native,join(output,platformDetails(platform).host),{recursive:true});
 if(['android','apple'].includes(platform)){
  mkdirSync(join(output,'testing/macos'),{recursive:true});cpSync(fixture,join(output,'testing/macos/ffi.dylib'));
  mkdirSync(join(output,'core/tests'),{recursive:true});cpSync(join(source,'core/tests/personal.hex'),join(output,'core/tests/personal.hex'));
 }
 writeFileSync(join(output,'pubspec.yaml'),readFileSync(join(output,'pubspec.yaml'),'utf8').replace(/^version: .+$/mu,'version: '+version));
 verifyConsumer(output,source,version,dependency?JSON.parse(readFileSync(join(dependency,'cc58.json'))):undefined,platform);
 return output;
}

// 同平台包的Mac宿主测试组件只链接本次SDK源码与声明的原生依赖。
export async function buildTestFixture({source,work,environment=process.env,runImpl=run}={}){
 if(process.platform!=='darwin')throw Error('SDK宿主测试组件需要macOS');
 const target='aarch64-apple-darwin',qr=join(work,'qr'),privateDir=join(work,'private'),output=join(work,'ffi.dylib');
 mkdirSync(privateDir,{recursive:true});writeFileSync(join(privateDir,'citizensdk_internal.h'),privateHeader);
 const execute=(cmd,args,extra={})=>runImpl(cmd,args,{cwd:source,env:{...environment,...extra}});
 await execute('rustup',['target','add',target]);
 await execute('cargo',['rustc','--manifest-path',join(source,'Cargo.toml'),'--locked','--release','--lib','--crate-type','staticlib','--target',target],{MACOSX_DEPLOYMENT_TARGET:'13.0'});
 const sdk=await runImpl('xcrun',['--sdk','macosx','--show-sdk-path'],{cwd:source,env:environment,capture:true});
 await execute('cmake',['-S',join(source,'core/cpp'),'-B',qr,'-G','Ninja','-DCMAKE_BUILD_TYPE=Release','-DCMAKE_SYSTEM_NAME=Darwin','-DCMAKE_OSX_SYSROOT='+sdk,'-DCMAKE_OSX_ARCHITECTURES=arm64','-DCMAKE_OSX_DEPLOYMENT_TARGET=13.0','-DCITIZENSDK_ZXING_SOURCE_DIR='+environment.CITIZENSDK_ZXING_SOURCE_DIR,'-DCITIZENSDK_DART_INCLUDE_DIR='+join(environment.FLUTTER_ROOT,'bin/cache/dart-sdk/include')]);
 await execute('cmake',['--build',qr,'--parallel']);
 await execute('xcrun',['--sdk','macosx','clang++','-std=c++17','-dynamiclib','-fPIC','-Wall','-Wextra','-Wpedantic','-Wconversion','-Wsign-conversion','-Werror','-I'+join(source,'include'),'-I'+join(source,'core/cpp'),'-I'+privateDir,join(source,'lib/test/cpp.cc'),
  ...[join(environment.CARGO_TARGET_DIR,target,'release/libcitizensdk.a'),join(qr,'libcitizensdk_qr.a'),join(qr,'libcitizensdk_dart.a'),join(qr,'zxing/core/libZXing.a')].map(lib=>'-Wl,-force_load,'+lib),
  '-framework','Security','-framework','SystemConfiguration','-framework','CoreFoundation','-lsqlite3','-lc++','-lz','-liconv','-lresolv','-o',output]);
 return output;
}

export async function packagePlatform(environment=process.env,{runImpl=run,fixtureImpl=buildTestFixture}={}){
 const {SDK_KEY:platform,SDK_VERSION:version,GITHUB_WORKSPACE:source,RUNNER_TEMP:temporary}=environment;
 const details=platformDetails(platform),base=join(source,'target/build');mkdirSync(base,{recursive:true});
 const work=mkdtempSync(join(base,'sdk-'));
 appendFileSync(environment.GITHUB_OUTPUT,'work='+work+'\n');
 const project=createFlutterSourceView(source,join(work,'source')),chain=join(work,'citizenchain');
 const execute=(command,args,options={})=>runImpl(command,args,{cwd:source,env:environment,...options});
 // 每条流程固定自己的共享源码提交，包内不引用另一条流程的产物。
 const chainCommit=readFileSync(join(source,'target/dependencies/chain-commit'),'utf8').trim();
 if(!/^[a-f0-9]{40}$/u.test(chainCommit))throw Error('共享源码提交无效');
 await execute('git',['init',chain]);
 await execute('git',['-C',chain,'fetch','--depth=1','https://github.com/'+chainRepository+'.git',chainCommit]);
 await execute('git',['-C',chain,'checkout','--detach','FETCH_HEAD']);
 applyDependencies(project,join(source,'target/dependencies'));
 const native=join(work,'native');mkdirSync(native);
 await execute('tar',['-xzf',join(temporary,'previous',sdkName(version,platform)+'.tgz'),'-C',native]);
 await execute(process.execPath,[join(source,'scripts/build.mjs'),'chains',join(project,'chains'),join(project,'Cargo.toml')]);
 // 使用原公开协议装配命令；产品编译脚本不变。
 const protocol=join(work,'protocol');mkdirSync(protocol);
 for(const name of ['pubspec.yaml','pubspec.lock','lib','include','android','darwin','linux','windows'])cpSync(join(source,name),join(protocol,name),{recursive:true});
 cpSync(join(project,'chains'),join(protocol,'chains'),{recursive:true});
 await execute(process.execPath,[join(source,'scripts/build.mjs'),'protocol',protocol,join(chain,'crates/protocol')]);
 const fixture=['android','apple'].includes(platform)?await fixtureImpl({source:project,work,environment}):undefined;
 const output=assemblePackage({source,native,output:join(work,'output'),version,platform,protocol,chains:join(project,'chains'),dependency:join(source,'target/dependencies'),fixture});
 const artifact=join(temporary,'sdk-'+environment.GITHUB_RUN_ID+'-'+environment.GITHUB_RUN_ATTEMPT);mkdirSync(artifact);
 const name=sdkName(version,platform),archive=join(artifact,name+'.zip');
 await execute('ditto',['-c','-k','--sequesterRsrc','--keepParent',output,archive]);
 const digest=createHash('sha256').update(readFileSync(archive)).digest('hex');
 const proof={product_id:'citizensdk',platform,software_version:version,git_commit_sha:environment.GITHUB_SHA,producer_run_id:Number(environment.GITHUB_RUN_ID),producer_run_attempt:Number(environment.GITHUB_RUN_ATTEMPT),dependencies:{cc58:JSON.parse(readFileSync(join(source,'target/dependencies/cc58.json'))),citizenchain:{commit:chainCommit}},assets:[{name:name+'.zip',sha256:digest}]};
 writeFileSync(join(artifact,name+'.json'),JSON.stringify(proof));
 writeFileSync(join(artifact,name+'.sha256'),digest+'  '+name+'.zip\n'+createHash('sha256').update(readFileSync(join(artifact,name+'.json'))).digest('hex')+'  '+name+'.json\n');
 await verifyPackage(artifact,{platform,version,sourceRun:proof.producer_run_id,sourceAttempt:proof.producer_run_attempt,sourceSha:proof.git_commit_sha});
 inspectArchive(archive,join(work,'inspect'),source,version,proof.dependencies.cc58,platform);
 appendFileSync(environment.GITHUB_OUTPUT,'zip_sha256='+digest+'\npath='+artifact+'\n');
 return artifact;
}

if(process.argv[1]&&resolve(process.argv[1])===fileURLToPath(import.meta.url)){
 const [kind,...args]=process.argv.slice(2),platform=process.env.SDK_KEY;
 const identity={platform,version:process.env.SDK_VERSION,sourceRun:Number(process.env.GITHUB_RUN_ID),sourceAttempt:Number(process.env.GITHUB_RUN_ATTEMPT),sourceSha:process.env.GITHUB_SHA};
 if(kind==='header')process.stdout.write(privateHeader);
 else if(kind==='selection-output'){
  const input=join(process.env.GITHUB_WORKSPACE,'target/dependencies');
  appendFileSync(process.env.GITHUB_OUTPUT,'cc58='+JSON.stringify(JSON.parse(readFileSync(join(input,'cc58.json'))))+'\nchain='+readFileSync(join(input,'chain-commit'),'utf8').trim()+'\n');
 }
 else if(kind==='selection')materializeDependencies(process.env);
 else if(kind==='package')await packagePlatform();
 else if(kind==='consume')await consume({...identity,directory:args[0],output:args[1],source:args[2]});
 else throw Error('未知SDK自动化入口');
}

export function materializeDependencies(environment){
 const source=environment.GITHUB_WORKSPACE,input=join(source,'target/dependencies');
 const proof=JSON.parse(environment.SDK_CC58),chain=environment.SDK_CHAIN;
 if(!/^[a-f0-9]{40}$/u.test(chain))throw Error('共享源码提交无效');
 const lock=readFileSync(join(source,'Cargo.lock'));
 if(createHash('sha256').update(lock).digest('hex')!==proof.lock_sha256||!lock.toString().includes('#'+proof.commit))throw Error('CC58锁定输入不一致');
 const manifest=readFileSync(join(source,'Cargo.toml'));
 if(!manifest.toString().includes('rev = "'+proof.commit+'"'))throw Error('CC58声明不一致');
 mkdirSync(input,{recursive:true});
 writeFileSync(join(input,'Cargo.toml'),manifest);writeFileSync(join(input,'Cargo.lock'),lock);
 writeFileSync(join(input,'cc58.json'),JSON.stringify(proof));writeFileSync(join(input,'chain-commit'),chain+'\n');
 return input;
}
