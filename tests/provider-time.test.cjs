const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const vm=require('node:vm');
const source=fs.readFileSync('static/app.js','utf8');
const visit={id:31,patient_id:7,start:'2026-10-13T09:00',end:'2026-10-13T09:20',provider:'Dr A',secondary_provider:'Hyg B',operatory:'Room A',is_hygiene:false,is_mirrored:true,status:'scheduled',reason:'Visit',pattern:'X//X',pattern_secondary:'/X//'};
function harness(values={}){
 const fields=Object.fromEntries(Object.entries({...visit,...values}).map(([name,value])=>[name,{value:String(value)}]));
 const controls={innerHTML:''},editor={dataset:{providerTimeEditor:'',duration:'20'},querySelector:()=>controls};
 const dialogs={'#fields':{innerHTML:''},'#dialog-title':{textContent:''},'#form-error':{textContent:''},'#dialog':{showModal(){},close(){}},'#patient-select':{value:''},'#content':{innerHTML:''}};
 const ctx=vm.createContext({state:{patients:[{id:7,name:'Alex'}],providers:[],operatories:[],appointments:[visit]},window:{enamelSessionEpoch:1,addEventListener(){}},document:{querySelector(){return null},querySelectorAll(){return[]}},console,URLSearchParams,day:'2026-10-13',patientId:7,tab:'Schedule',localDate:()=> '2026-10-13',patient:()=>({name:'Alex'}),current:()=>({id:7,name:'Alex'}),date:s=>s,render(){},load:async()=>{},notify(e){if(e?.message)throw e},localStorage:{setItem(){}},appointmentProcedures:()=>'',appointmentSelection:()=>[91],queuedProcedures:()=>'',queueProcedureSelection:()=>[91],patientField:()=>'',submitForm:null});
 vm.runInContext(source.slice(source.indexOf('const $='),source.indexOf('const tabs=')),ctx);
 vm.runInContext(source.slice(source.indexOf('function btn('),source.indexOf('const patientTabs=')),ctx);
 vm.runInContext(source.slice(source.indexOf('const field='),source.indexOf('const patientField=')),ctx);
 vm.runInContext('const views={Schedule(){}};',ctx);
 vm.runInContext(source.slice(source.indexOf("let scheduleMode='day'"),source.indexOf('\nconst priorManage=')),ctx);
 ctx.document.querySelector=selector=>{
  if(selector==='#fields [data-provider-time-editor]')return editor;
  const match=selector.match(/^#fields \[name=(.*)\]$/);if(match)return fields[match[1]]||(fields[match[1]]={value:''});
  return dialogs[selector]||null;
 };
 vm.runInContext(source.slice(source.indexOf('function show('),source.indexOf('\n',source.indexOf('function show('))),ctx);
 return {ctx,fields,editor,controls,run:expression=>vm.runInContext(expression,ctx)};
}
test('provider intervals preserve full-visit legacy values, include single first-cell visits, and report assistant-only gaps',()=>{
 const {run}=harness();
 assert.deepEqual(JSON.parse(run('JSON.stringify(providerTimeSpans("",20))')),[[0,20]]);
 assert.deepEqual(JSON.parse(run('JSON.stringify(providerTimeSpans("/XX/",20))')),[[5,15]]);
 assert.deepEqual(JSON.parse(run('JSON.stringify(providerTimeSpans("////",20))')),[]);
 assert.equal(run(`providerTimeSummary(${JSON.stringify(visit)})`).includes('Assistant-only: 09:10–09:15'),true);
 assert.match(run(`providerTimeSummary(${JSON.stringify({...visit,pattern:'////',pattern_secondary:'////'})})`),/No provider time[\s\S]*Assistant-only: 09:00–09:20/);
 assert.equal(run('providerTimeSummary({})'),'');
 assert.deepEqual(JSON.parse(run(`JSON.stringify(mirroredProviderTime(${JSON.stringify({...visit,pattern_secondary:'X///'})}))`)),{from:0,to:5,label:'09:00–09:05'});
 assert.deepEqual(JSON.parse(run(`JSON.stringify(mirroredProviderTime(${JSON.stringify({...visit,pattern_secondary:'////'})}))`)),{from:0,to:20,label:'No provider time'});
});
test('hygiene roles change the named treating and visiting provider without swapping stored patterns',()=>{
 const {run}=harness(),html=run(`providerTimeSummary(${JSON.stringify({...visit,is_hygiene:true,provider:'<Dr A>'})})`);
 assert.match(html,/Treating · Hyg B: 09:00–09:05, 09:15–09:20/);
 assert.match(html,/Visiting · &lt;Dr A&gt;: 09:05–09:10/);
 assert.doesNotMatch(html,/<Dr A>/);
 assert.equal(run('providerTimeRoles({provider:"Dr A",secondary_provider:"Hyg B",is_hygiene:"true"}).treating'),'Hyg B');
 assert.equal(run('providerTimeRoles({provider:"Dr A",secondary_provider:"",is_hygiene:true}).treating'),'Dr A');
});
test('opening the time editor preserves empty legacy patterns until explicit accessible customization',()=>{
 const {run,fields,controls}=harness({pattern:'',pattern_secondary:''});
 run('renderProviderTimeEditor()');assert.equal(fields.pattern.value,'');assert.equal(fields.pattern_secondary.value,'');
 assert.match(controls.innerHTML,/Customize five-minute blocks/);
 run('changeProviderTime("provider-time-customize:pattern")');assert.equal(fields.pattern.value,'XXXX');
 assert.match(controls.innerHTML,/aria-pressed="true"/);assert.match(controls.innerHTML,/09:00 to 09:05 · Needed/);
 run('changeProviderTime("provider-time-toggle:pattern:1")');assert.equal(fields.pattern.value,'X/XX');
 assert.match(controls.innerHTML,/aria-pressed="false" aria-label="Treating provider · Dr A · 09:05 to 09:10 · Not needed"/);
 assert.equal(fields.pattern_secondary.value,'');
 run('changeProviderTime("provider-time-reset:pattern")');assert.equal(fields.pattern.value,'');
 fields.secondary_provider.value='';assert.throws(()=>run('changeProviderTime("provider-time-customize:pattern_secondary")'),/Assign this provider/);
});
test('duration edits never silently mutate timing; explicit resize crops right or adds not-needed cells',()=>{
 const {run,fields,controls}=harness();
 fields.end.value='2026-10-13T09:30';run('renderProviderTimeEditor()');assert.equal(fields.pattern.value,'X//X');
 assert.match(controls.innerHTML,/Stored provider time covers 20 minutes/);assert.match(controls.innerHTML,/removes blocks beyond the new end or adds not-needed blocks/);
 assert.throws(()=>run('validateProviderTimes(providerTimeDraft().d)'),/explicitly resize/);
 run('changeProviderTime("provider-time-resize:pattern")');assert.equal(fields.pattern.value,'X//X//');
 run('changeProviderTime("provider-time-resize:pattern_secondary")');assert.equal(fields.pattern_secondary.value,'/X////');
 run('validateProviderTimes(providerTimeDraft().d)');
 fields.end.value='2026-10-13T09:10';run('renderProviderTimeEditor()');assert.equal(fields.pattern.value,'X//X//');
 run('changeProviderTime("provider-time-resize:pattern")');assert.equal(fields.pattern.value,'X/');
 fields.pattern_secondary.value='';run('changeProviderTime("provider-time-resize:pattern_secondary")');assert.equal(fields.pattern_secondary.value,'');
});
test('form save refuses changed duration and missing visiting provider while legacy timing remains valid',()=>{
 const {ctx,run,fields}=harness();let saved=0;ctx.save=()=>{saved++};
 run('show("Visit",providerTimeFields(state.appointments[0]),save)');
 const input={...visit,end:'2026-10-13T09:30'};
 assert.throws(()=>ctx.submitForm(input),/duration changed/);assert.equal(saved,0);
 assert.throws(()=>ctx.submitForm({...visit,secondary_provider:''}),/second provider/);assert.equal(saved,0);
 assert.throws(()=>ctx.submitForm({...visit,end:'2026-10-13T09:17'}),/duration changed/);
 ctx.submitForm({...input,pattern:'',pattern_secondary:''});assert.equal(saved,1);
 assert.equal(fields.pattern.value,visit.pattern,'Failed submissions must not discard draft timing');
});
function schedulingForms(){
 const fixture=harness(),{ctx,run}=fixture,calls=[];ctx.api=async(path,body,method='POST')=>{calls.push({path,body:structuredClone(body),method});return {appointment:{start:visit.start}}};
 // These tests exercise production action callbacks; interactive editor behavior is covered above.
 ctx.show=(title,html,save)=>{ctx.submitForm=save};
 vm.runInContext(source.slice(source.indexOf('function selectField('),source.indexOf('function extendedPatientFields(')),ctx);
 vm.runInContext(source.slice(source.indexOf('async function act(action)'),source.indexOf("document.addEventListener('click'")),ctx);
 return {...fixture,calls};
}
test('create, guarded edit, queue create/edit/manual book all submit both provider-time patterns unchanged',async()=>{
 const {ctx,run,calls}=schedulingForms(),input={...visit,patient_id:'7',is_hygiene:'true',is_mirrored:'true',duration_minutes:'20',priority:'normal'};
 for(const action of ['appointment','reschedule:31']){await run(`act('${action}')`);await ctx.submitForm(input)}
 ctx.state.appointment_queue=[{...visit,id:44,revision:2,duration_minutes:20}];
 vm.runInContext(source.slice(source.indexOf('const queueBaseAct=act;'),source.indexOf('let queuedSlotSearch=')),ctx);
 for(const action of ['queue-create','queue-edit:44','queue-book:44']){await run(`act('${action}')`);await ctx.submitForm(input)}
 assert.deepEqual(calls.map(call=>call.path),['appointments','appointments/31/edit','appointment-queue','appointment-queue/44','appointment-queue/44/book']);
 for(const call of calls){const body=call.body.details||call.body;assert.equal(body.pattern,visit.pattern);assert.equal(body.pattern_secondary,visit.pattern_secondary)}
});
test('standalone availability query and selected-slot booking retain both patterns',async()=>{
 const {ctx,run,fields,calls}=schedulingForms();let query;
 vm.runInContext(source.slice(source.indexOf('const schedulingBaseAct=act;'),source.indexOf("document.addEventListener('change',async e=>{if(e.target.id==='schedule-provider')")),ctx);
 ctx.fetch=async url=>{query=new URL(url,'http://localhost').searchParams;return{ok:true,json:async()=>({slots:[visit],total:1})}};
 await run("act('availability')");await ctx.submitForm({...visit,patient_id:'7',date_from:'2026-10-13',date_to:'2026-10-13',duration_minutes:'20',is_hygiene:'false',is_mirrored:'true'});
 assert.equal(query.get('pattern'),visit.pattern);assert.equal(query.get('pattern_secondary'),visit.pattern_secondary);
 await run("act('book-slot:0:7')");assert.equal(fields.pattern.value,visit.pattern);assert.equal(fields.pattern_secondary.value,visit.pattern_secondary);
 await ctx.submitForm({...visit,pattern:fields.pattern.value,pattern_secondary:fields.pattern_secondary.value});
 assert.equal(calls[0].body.pattern,visit.pattern);assert.equal(calls[0].body.pattern_secondary,visit.pattern_secondary);
});
test('queue search preserves effective server patterns through selected-slot booking',async()=>{
 const {ctx,run,calls}=schedulingForms();let query;ctx.state.appointment_queue=[{...visit,id:44,revision:2,duration_minutes:20}];
 vm.runInContext(source.slice(source.indexOf('let queuedSlotSearch='),source.indexOf('let confirmationQueueOpen=')),ctx);
 ctx.fetch=async url=>{query=new URL(url,'http://localhost').searchParams;return{ok:true,json:async()=>({entry:{pattern:'XX//',pattern_secondary:'//XX'},slots:[visit],total:1,offset:0})}};
 await run("act('queue-find:44')");await ctx.submitForm({...visit,date_from:'2026-10-13',date_to:'2026-10-13',is_hygiene:'false',is_mirrored:'true'});
 assert.equal(query.get('pattern'),visit.pattern);assert.equal(query.get('pattern_secondary'),visit.pattern_secondary);
 await run("act('queue-slot-book:0')");assert.equal(calls[0].body.pattern,'XX//');assert.equal(calls[0].body.pattern_secondary,'//XX');
});
test('pin snapshots and appointment change history explain both patterns as intervals',()=>{
 const {ctx,run}=harness();Object.assign(ctx,{act:()=>{},attendanceRole:()=>true,confirmationQueueOpen:false,queuedSlotSearch:null,queuedSlotRequest:0});
 vm.runInContext(source.slice(source.indexOf('let schedulingPins='),source.indexOf("document.addEventListener('dragstart'")),ctx);
 assert.equal(run('pinSnapshot(state.appointments[0]).pattern'),visit.pattern);assert.equal(run('pinSnapshot(state.appointments[0]).pattern_secondary'),visit.pattern_secondary);
 assert.match(run('pinAssignmentDetails({...pinSnapshot(state.appointments[0]),duration_minutes:20})'),/Treating · Dr A: 0 min–5 min, 15 min–20 min/);
 vm.runInContext(source.slice(source.indexOf('function renderVisitChanges('),source.indexOf('\nconst rescheduleReloadBaseAct=')),ctx);
 const html=run(`renderVisitChanges({changes:{appointment_id:31,includes_creation:true,events:[{recorded_at:'2026-10-13',kind:'edit',before:${JSON.stringify({...visit,pattern:'',pattern_secondary:''})},after:${JSON.stringify(visit)}}]}})`);
 assert.match(html,/Treating-provider time:<\/b> Full visit → 09:00–09:05, 09:15–09:20/);
 assert.match(html,/Visiting-provider time:<\/b> Full visit → 09:05–09:10/);
 assert.doesNotMatch(html,/X\/\/X/);
});
test('provider-time arithmetic uses wall-clock minutes through DST transitions and rejects whitespace patterns',()=>{
 const {run}=harness();
 assert.equal(run('providerTimeDuration({start:"2026-03-08T01:30",end:"2026-03-08T03:30"})'),120);
 assert.equal(run('providerTimeDuration({start:"2026-11-01T01:30",end:"2026-11-01T02:30"})'),60);
 assert.equal(run('providerTimePoint({start:"2026-03-08T01:30"},60)'),'02:30');
 assert.throws(()=>run('validateProviderTimes({duration_minutes:20,pattern:" X//"})'),/five-minute needed/);
 assert.throws(()=>run('validateProviderTimes({duration_minutes:20,pattern:"X\\nXX"})'),/five-minute needed/);
});
test('recall scheduling forwards edited treating and visiting provider patterns',async()=>{
 const {ctx,run,calls}=schedulingForms();ctx.state.recalls=[{id:8,patient_id:7,revision:3,due_date:'2026-10-13',kind:'Routine exam'}];
 const start=source.indexOf("if(action.startsWith('recall-schedule:'))"),end=source.indexOf('\n',start);
 vm.runInContext(`async function scheduleRecall(action){${source.slice(start,end)}}`,ctx);
 await run('scheduleRecall("recall-schedule:8")');await ctx.submitForm(visit);
 assert.equal(calls[0].path,'recalls/8/schedule');assert.equal(calls[0].body.pattern,visit.pattern);assert.equal(calls[0].body.pattern_secondary,visit.pattern_secondary);assert.equal(calls[0].body.revision,3);
});

test('provider-time labels retain nonzero seconds while ordinary boundaries stay minute-only',()=>{
 const {run}=harness();
 assert.equal(run('providerTimePoint({start:"2026-10-13T09:00:30"},5)'),'09:05:30');
 assert.equal(run('providerTimePoint({start:"2026-10-13T09:00:30"},10)'),'09:10:30');
 assert.equal(run('providerTimePoint({start:"2026-10-13T09:00:00"},5)'),'09:05');
 assert.equal(run('providerTimeRange({start:"2026-10-13T09:00:30"},providerTimeSpans("XX",10))'),'09:00:30–09:10:30');
});
