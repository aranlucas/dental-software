const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const vm=require('node:vm');
const source=fs.readFileSync('static/app.js','utf8');
const base={patient_id:'7',start:'2026-10-13T09:00',end:'2026-10-13T09:30',provider:'Dr A',secondary_provider:'Hyg B',is_hygiene:'false',pattern:'XXXXXX',pattern_secondary:'//XX//',timing_token:'',time_locked:'true'};
const quote={patient_id:7,procedure_ids:[9,3],pattern:'/XX/',duration_minutes:20,sources:[{procedure_id:9,code:'FIX',time_pattern:'/X/',catalog_version_id:8,status:'planned'},{procedure_id:3,code:'CHECK',time_pattern:'X',catalog_version_id:null,status:'completed'}],expected_token:'timing-123'};
function harness(values={}){
 const fields={};for(const [key,value]of Object.entries({...base,...values}))if(value!==null)fields[key]={value:String(value)};
 const result={innerHTML:''},controls={innerHTML:''},section={dataset:{procedureTimingPreview:'',patientId:'7'},querySelector:()=>result},editor={dataset:{providerTimeEditor:'',duration:'30'},querySelector:()=>controls},calls=[];
 const ctx=vm.createContext({structuredClone,URLSearchParams,window:{enamelSessionEpoch:1,enamelStaff:{role:'admin'},addEventListener(event,handler){this.listeners??={};this.listeners[event]=handler}},document:{querySelector(){},querySelectorAll(){}},state:{appointments:[],providers:[],operatories:[],patients:[{id:7,name:'Alex'}]},patientId:7,tab:'Schedule',day:'2026-10-13',localDate:()=> '2026-10-13',views:{Schedule(){},Treatment(){return''},Manage(){return''}},submitForm:()=>{},api:async(path,body,method)=>{calls.push({path,body:structuredClone(body),method});return quote},notify(e){if(e)throw e},render(){},patient:()=>({name:'Alex'}),current:()=>({name:'Alex'}),date:s=>s});
 vm.runInContext(source.slice(source.indexOf('const $='),source.indexOf('const tabs=')),ctx);
 vm.runInContext(source.slice(source.indexOf('function btn('),source.indexOf('const patientTabs=')),ctx);
 vm.runInContext(source.slice(source.indexOf('const field='),source.indexOf('const patientField=')),ctx);
 vm.runInContext(source.slice(source.indexOf("let scheduleMode='day'"),source.indexOf('\nconst priorManage=')),ctx);
 let selected=[9,3];
 ctx.document.querySelector=selector=>{
  if(selector==='#fields [data-procedure-timing-preview]')return section;
  if(selector==='#fields [data-provider-time-editor]')return editor;
  const match=selector.match(/^#fields \[name=(.*)\]$/);return match?fields[match[1]]:null;
 };
 ctx.document.querySelectorAll=selector=>selector==='#fields [name=attached_procedure]:checked,#fields [name=queue_procedure]:checked'?selected.map(id=>({value:String(id)})):[];
 return {ctx,fields,section,result,editor,calls,setSelected(ids){selected=ids},run:expression=>vm.runInContext(expression,ctx)};
}
test('preview preserves ordered selected procedures and shows exact changes without editing the draft',async()=>{
 const {run,calls,fields,result}=harness(),before=JSON.stringify(fields);
 await run('procedureTimingAction("procedure-timing-preview")');
 assert.deepEqual(calls[0],{path:'procedures/time-preview',body:{patient_id:7,procedure_ids:[9,3],provider:'Dr A',secondary_provider:'Hyg B'},method:undefined});
 assert.equal(JSON.stringify(fields),before);assert.match(result.innerHTML,/Proposed timing/);assert.match(result.innerHTML,/2026-10-13T09:30/);assert.match(result.innerHTML,/2026-10-13T09:20/);assert.match(result.innerHTML,/Visiting-provider time/);assert.match(result.innerHTML,/completed/);assert.match(result.innerHTML,/Catalog version #8/);
 assert.throws(()=>run('validateProcedureTimingDraft()'),/Apply the proposed timing/);
});
test('apply sets the reviewed draft duration and patterns, preserves secondary occupied cells, and carries token',async()=>{
 const {run,fields,result}=harness();await run('procedureTimingAction("procedure-timing-preview")');await run('procedureTimingAction("procedure-timing-apply")');
 assert.equal(fields.end.value,'2026-10-13T09:20');assert.equal(fields.pattern.value,'/XX/');assert.equal(fields.pattern_secondary.value,'//XX');assert.equal(fields.timing_token.value,'timing-123');
 run('validateProcedureTimingDraft()');assert.match(result.innerHTML,/Applied to this draft/);
 assert.equal(run('appointmentFormValues({timing_token:"timing-123"}).timing_token'),'timing-123');assert.equal(run('"timing_token" in appointmentFormValues({timing_token:""})'),false);
});
test('queue draft apply uses duration minutes, keeps empty full-visit secondary unchanged, and preserves seconds in appointment end',async()=>{
 const queue=harness({start:null,end:null,duration_minutes:'30',pattern_secondary:''});await queue.run('procedureTimingAction("procedure-timing-preview")');await queue.run('procedureTimingAction("procedure-timing-apply")');
 assert.equal(queue.fields.duration_minutes.value,'20');assert.equal(queue.fields.pattern_secondary.value,'');
 const visit=harness({start:'2026-10-13T09:00:30',end:'2026-10-13T09:30:30'});await visit.run('procedureTimingAction("procedure-timing-preview")');await visit.run('procedureTimingAction("procedure-timing-apply")');assert.equal(visit.fields.end.value,'2026-10-13T09:20:30');
});
test('every material draft change invalidates applied token until explicit manual choice or new preview',async()=>{
 for(const key of ['patient_id','pattern','pattern_secondary','end']){
  const {run,fields,result}=harness();await run('procedureTimingAction("procedure-timing-preview")');await run('procedureTimingAction("procedure-timing-apply")');fields[key].value+='changed';
  assert.throws(()=>run('validateProcedureTimingDraft()'),/Recalculate procedure timing/);assert.equal(fields.timing_token.value,'');assert.match(result.innerHTML,/draft or selected procedures changed/);
  await run('procedureTimingAction("procedure-timing-manual")');run('validateProcedureTimingDraft()');assert.match(result.innerHTML,/Timing is locked/);
 }
 const fixture=harness();await fixture.run('procedureTimingAction("procedure-timing-preview")');await fixture.run('procedureTimingAction("procedure-timing-apply")');fixture.setSelected([3,9]);assert.throws(()=>fixture.run('validateProcedureTimingDraft()'),/Recalculate procedure timing/);
});
test('in-flight responses cannot apply to changed selection, session, or replacement form',async()=>{
 for(const change of ['selection','session','form']){
  const fixture=harness();let resolve;fixture.ctx.api=()=>new Promise(r=>{resolve=r});const pending=fixture.run('procedureTimingAction("procedure-timing-preview")');
  if(change==='selection')fixture.setSelected([9]);if(change==='session')fixture.ctx.window.enamelSessionEpoch++;if(change==='form')fixture.ctx.submitForm=()=>{};
  resolve(quote);await pending;assert.equal(fixture.fields.timing_token.value,'');assert.equal(fixture.fields.pattern.value,'XXXXXX');assert.doesNotMatch(fixture.result.innerHTML,/Apply timing to draft/);
  await assert.rejects(()=>fixture.run('procedureTimingAction("procedure-timing-apply")'),/Preview the current draft again/);
 }
});
test('missing timing errors leave draft unchanged and require an explicit manual choice before save',async()=>{
 const {ctx,run,fields,result}=harness();ctx.api=async()=>{throw Error('Procedure FIX has no timing configured')};await run('procedureTimingAction("procedure-timing-preview")');
 assert.equal(fields.pattern.value,'XXXXXX');assert.equal(fields.end.value,base.end);assert.match(result.innerHTML,/no timing configured/);assert.throws(()=>run('validateProcedureTimingDraft()'),/Recalculate procedure timing/);
 await run('procedureTimingAction("procedure-timing-manual")');run('validateProcedureTimingDraft()');
});
test('preview escapes source metadata and explicit secondary extension adds only not-needed blocks',async()=>{
 const {ctx,run,fields,result}=harness({pattern_secondary:'X/////'});ctx.api=async()=>({...quote,duration_minutes:40,pattern:'/XXXXXX/',sources:[{...quote.sources[0],code:'<script>bad</script>',status:'<planned>'}]});
 await run('procedureTimingAction("procedure-timing-preview")');assert.match(result.innerHTML,/&lt;script&gt;bad&lt;\/script&gt;/);assert.doesNotMatch(result.innerHTML,/<script>|<planned>/);
 await run('procedureTimingAction("procedure-timing-apply")');assert.equal(fields.pattern_secondary.value,'X///////');
});
function catalogHarness(){
 const fixture=harness(),{ctx,run}=fixture;ctx.state.procedure_catalog_versions=[{id:8,revision:1,code:'FIX',description:'Repair',medical_code:'',time_pattern:'/XX/',active:true}];ctx.state.procedures=[{id:9,patient_id:7,status:'planned',code:'FIX',description:'Repair',time_pattern:'/XX/'}];ctx.window.enamelStaff={role:'admin'};ctx.clinicalRole=()=>true;ctx.related=key=>ctx.state[key]||[];ctx.act=async()=>{};ctx.initialFeeFields=()=>'';ctx.optionalProviderField=()=>'';ctx.fetch=async()=>({ok:true,json:async()=>({clinics:[],defaults:{fee_mode:'manual',use_medical_fees:false}})});
 const form={elements:{}};for(const key of ['fee_mode','medical_pricing','pricing_provider_id','pricing_clinic_id','pricing_date','fee','catalog_version_id','code','medical_code','description','time_pattern','is_hygiene','timing_source','provider_id'])form.elements[key]={value:'',addEventListener(type,fn){this[type]=fn}};
 const priorQuery=ctx.document.querySelector;ctx.document.querySelector=selector=>selector==='#form'?form:priorQuery(selector);ctx.show=(title,html,save)=>{ctx.submitForm=save;ctx.formHtml=html};
 vm.runInContext(source.slice(source.indexOf('function latestProviderTimings()'),source.indexOf('let initialFeeReview=')),ctx);
 return {...fixture,form};
}
test('catalog revisions expose timing and preserve expected-version guard',async()=>{
 const {ctx,run,calls}=catalogHarness();await run('act("catalog-edit:8")');assert.match(ctx.formHtml,/name="time_pattern"/);assert.match(ctx.formHtml,/five minutes of provider time/);
 await ctx.submitForm({code:'FIX',description:'Repair',category:'',medical_code:'',time_pattern:'//XX/',active:'true',reason:'Reviewed'});assert.equal(calls[0].path,'procedure-catalog');assert.equal(calls[0].body.time_pattern,'//XX/');assert.equal(calls[0].body.expected_version_id,8);
});
test('procedure create follows selected catalog timing and manual timing survives both fee modes',async()=>{
 const {ctx,run,form,calls}=catalogHarness();await run('act("procedure")');form.elements.catalog_version_id.value='8';form.elements.catalog_version_id.change();assert.equal(form.elements.time_pattern.value,'/XX/');assert.equal(form.elements.time_pattern.readOnly,true);
 form.elements.catalog_version_id.value='';form.elements.catalog_version_id.change();assert.equal(form.elements.time_pattern.value,'');assert.equal(form.elements.time_pattern.readOnly,false);
 const input={code:'MAN',description:'Manual',medical_code:'',time_pattern:'X/',tooth:'',surfaces:'',fee:'10',priority:'1',fee_mode:'manual'};await ctx.submitForm(input);assert.equal(calls[0].path,'procedures');assert.equal(calls[0].body.time_pattern,'X/');
 ctx.api=async(path,body)=>{calls.push({path,body});return {missing:false,fee_cents:1000}};ctx.crypto={randomUUID:()=> 'request-1'};await ctx.submitForm({...input,fee_mode:'schedule',pricing_provider_id:'1',pricing_date:'2026-10-13'});assert.equal(calls[1].path,'procedures/price-preview');assert.equal(calls[1].body.procedure.time_pattern,'X/');assert.equal(ctx.initialFeeReview.procedure.time_pattern,'X/');
});
test('planned procedure timing editor submits expected snapshot and refuses a changed session',async()=>{
 const {ctx,run,calls}=catalogHarness();await run('act("procedure-time:9")');await ctx.submitForm({time_pattern:'///X/'});assert.equal(calls[0].path,'procedures/9/timing');assert.deepEqual(calls[0].body.expected,ctx.state.procedures[0]);assert.equal(calls[0].body.time_pattern,'///X/');
 ctx.window.enamelSessionEpoch++;assert.throws(()=>ctx.submitForm({time_pattern:'X'}),/Patient or session changed/);assert.equal(calls.length,1);
});
test('appointment and queue create/edit payloads carry an applied token and omit empty manual tokens',async()=>{
 const {ctx,run,calls}=harness();Object.assign(ctx,{patientField:()=>'',appointmentProcedures:()=>'',appointmentSelection:()=>[9,3],queuedProcedures:()=>'',queueProcedureSelection:()=>[9,3],show:(title,html,save)=>{ctx.submitForm=save;ctx.formHtml=html}});
 ctx.state.appointments=[{id:12,patient_id:7,...base,procedure_ids:[9,3]}];ctx.state.appointment_queue=[{id:55,patient_id:7,revision:3,duration_minutes:30,...base,procedure_ids:[9,3]}];
 vm.runInContext(source.slice(source.indexOf('function selectField('),source.indexOf('function extendedPatientFields(')),ctx);
 vm.runInContext(source.slice(source.indexOf('async function act(action)'),source.indexOf("document.addEventListener('click'")),ctx);
 vm.runInContext(source.slice(source.indexOf('const queueBaseAct=act;'),source.indexOf('let queuedSlotSearch=')),ctx);
 for(const action of ['appointment','reschedule:12','queue-create','queue-edit:55']){
  await run(`act('${action}')`);assert.match(ctx.formHtml,/data-procedure-timing-preview/);assert.match(ctx.formHtml,action==='appointment'||action==='queue-create'?/name="time_locked" value="false"/:/name="time_locked" value="true"/);
  await ctx.submitForm({...base,patient_id:'7',reason:'Visit',duration_minutes:'20',end:'2026-10-13T09:20',pattern:quote.pattern,pattern_secondary:'//XX',priority:'normal',time_locked:'false',timing_token:quote.expected_token});
 }
 for(const call of calls){const body=call.body.details||call.body;assert.equal(body.timing_token,quote.expected_token);assert.equal(body.time_locked,false);assert.equal(body.pattern,quote.pattern);assert.deepEqual(body.procedure_ids,[9,3])}
 assert.equal(calls[1].body.expected_appointment.id,12);assert.equal(calls[3].body.revision,3);
 await run('act("queue-create")');await ctx.submitForm({...base,reason:'Manual',duration_minutes:'30',timing_token:''});assert.equal('timing_token' in calls[4].body,false);
 for(const action of ['queue-book:55']){await run(`act('${action}')`);assert.doesNotMatch(ctx.formHtml,/data-procedure-timing-preview/)}
});

test('procedure-derived preview is clinical-only and logout clears retained patient preview state',async()=>{
 const {ctx,run,fields}=harness();
 for(const role of ['receptionist','billing','read_only']){ctx.window.enamelStaff.role=role;assert.equal(run('procedureTimingPreviewFields(7)'),'');await assert.rejects(()=>run('procedureTimingAction("procedure-timing-preview")'),/Clinical access/)}
 for(const role of ['admin','clinician']){ctx.window.enamelStaff.role=role;assert.match(run('procedureTimingPreviewFields(7)'),/Preview procedure timing/)}
 await run('procedureTimingAction("procedure-timing-preview")');assert.equal(run('procedureTimingReview.original.patient_id'),7);
 ctx.window.listeners['enamel-logout']();assert.equal(run('procedureTimingReview'),null);assert.equal(fields.timing_token.value,'');
});
test('opening an automatic stored visit preserves timing; unlocking explicitly derives and applies',async()=>{
 const stored=harness({time_locked:'false'});stored.run('initializeProcedureTimingForm()');assert.equal(stored.calls.length,0);assert.equal(stored.fields.pattern.value,base.pattern);stored.run('validateProcedureTimingDraft()');
 const {run,fields,calls,result}=harness();run('initializeProcedureTimingForm()');await run('procedureTimingModeChanged("false")');assert.equal(calls.length,1);assert.equal(fields.time_locked.value,'false');assert.equal(fields.pattern.value,quote.pattern);assert.equal(fields.end.value,'2026-10-13T09:20');assert.equal(fields.pattern_secondary.value,'//XX');assert.equal(fields.timing_token.value,quote.expected_token);assert.match(result.innerHTML,/Automatically updated/);run('validateProcedureTimingDraft()');
});
test('automatic selection additions/removals derive new timing and empty selection retains current timing',async()=>{
 const fixture=harness({time_locked:'false'}),{ctx,run,fields,calls,setSelected,result}=fixture;
 ctx.api=async(path,body)=>{calls.push({path,body});const minutes=body.procedure_ids.length*10;return {...quote,procedure_ids:body.procedure_ids,pattern:'X'.repeat(minutes/5),duration_minutes:minutes,expected_token:'token-'+body.procedure_ids.join('-')}};
 setSelected([9]);run('initializeProcedureTimingForm()');assert.equal(calls.length,0);
 setSelected([9,3]);await run('procedureTimingSelectionChanged()');assert.equal(fields.end.value,'2026-10-13T09:20');assert.equal(fields.time_locked.value,'false');assert.equal(fields.timing_token.value,'token-9-3');
 setSelected([3]);await run('procedureTimingSelectionChanged()');assert.equal(fields.end.value,'2026-10-13T09:10');assert.equal(fields.pattern.value,'XX');
 setSelected([]);await run('procedureTimingSelectionChanged()');assert.equal(calls.length,2);assert.equal(fields.end.value,'2026-10-13T09:10');assert.equal(fields.pattern.value,'XX');assert.equal(fields.timing_token.value,'');assert.equal(fields.time_locked.value,'false');assert.match(result.innerHTML,/No procedures selected/);run('validateProcedureTimingDraft()');
});
test('automatic missing-source error and pending work block saving until timing is locked',async()=>{
 const {ctx,run,fields,result}=harness();let reject;ctx.api=()=>new Promise((resolve,no)=>{reject=no});run('initializeProcedureTimingForm()');const pending=run('procedureTimingModeChanged("false")');assert.throws(()=>run('validateProcedureTimingDraft()'),/Recalculate procedure timing/);reject(Error('Selected procedure has no timing'));await pending;assert.match(result.innerHTML,/no timing/);assert.throws(()=>run('validateProcedureTimingDraft()'),/Recalculate procedure timing/);
 const before=[fields.pattern.value,fields.pattern_secondary.value,fields.end.value];await run('procedureTimingModeChanged("true")');assert.deepEqual([fields.pattern.value,fields.pattern_secondary.value,fields.end.value],before);assert.equal(fields.time_locked.value,'true');run('validateProcedureTimingDraft()');
});
test('rapid selection changes and locking discard late quotes without changing current timing',async()=>{
 const {ctx,run,fields,setSelected}=harness({time_locked:'false'}),pending=[];ctx.api=(path,body)=>new Promise(resolve=>pending.push({resolve,body}));run('initializeProcedureTimingForm()');
 setSelected([9]);const first=run('procedureTimingSelectionChanged()');await Promise.resolve();setSelected([9,3]);const second=run('procedureTimingSelectionChanged()');await Promise.resolve();assert.equal(pending.length,2);
 pending[1].resolve({...quote,pattern:'XXX',duration_minutes:15,expected_token:'latest'});await second;assert.equal(fields.pattern.value,'XXX');assert.equal(fields.timing_token.value,'latest');
 pending[0].resolve({...quote,pattern:'X',duration_minutes:5,expected_token:'stale'});await first;assert.equal(fields.pattern.value,'XXX');assert.equal(fields.timing_token.value,'latest');
 setSelected([3]);const third=run('procedureTimingSelectionChanged()');await Promise.resolve();await run('procedureTimingModeChanged("true")');pending[2].resolve({...quote,pattern:'X',duration_minutes:5,expected_token:'late-locked'});await third;assert.equal(fields.pattern.value,'XXX');assert.equal(fields.time_locked.value,'true');assert.equal(fields.timing_token.value,'');
});
test('manual timing input and five-minute toggles lock automatic timing and cancel pending quotes',async()=>{
 for(const name of ['start','end','duration_minutes','pattern','pattern_secondary']){
  const {ctx,run,fields}=harness({time_locked:'false',duration_minutes:'30'}),listeners={};ctx.document.addEventListener=(event,callback)=>listeners[event]=callback;
  const start=source.indexOf("document.addEventListener('change',async e=>{if(!e.target.closest('#fields'))"),end=source.indexOf('\n\nlet accountAsOf=',start);vm.runInContext(source.slice(start,end),ctx);
  let resolve;ctx.api=()=>new Promise(r=>{resolve=r});const pending=run('procedureTimingAction("procedure-timing-preview")');fields[name].value+='0';listeners.input({target:{name,closest:()=>true}});assert.equal(fields.time_locked.value,'true');assert.equal(fields.timing_token.value,'');resolve(quote);await pending;assert.equal(fields.pattern.value,name==='pattern'?base.pattern+'0':base.pattern);
 }
 const blocks=harness({time_locked:'false'});blocks.run('changeProviderTime("provider-time-toggle:pattern:0")');assert.equal(blocks.fields.time_locked.value,'true');assert.equal(blocks.fields.pattern.value,'/XXXXX');
});
test('metadata changes preserve an applied quote and locked procedure selection keeps manual timing',async()=>{
 const {run,fields,setSelected,calls}=harness();await run('procedureTimingAction("procedure-timing-preview")');await run('procedureTimingAction("procedure-timing-apply")');
 for(const name of ['is_hygiene'])fields[name].value+='changed';run('invalidateProcedureTimingReview()');run('validateProcedureTimingDraft()');assert.equal(fields.timing_token.value,quote.expected_token);
 setSelected([9]);await run('procedureTimingSelectionChanged()');assert.equal(calls.length,1);assert.equal(fields.time_locked.value,'true');assert.equal(fields.pattern.value,quote.pattern);assert.equal(fields.timing_token.value,'');run('validateProcedureTimingDraft()');
});
test('nonclinical staff cannot unlock and procedure selection changes preserve current timing by locking',async()=>{
 const {ctx,run,fields,setSelected}=harness({time_locked:'false'});ctx.window.enamelStaff.role='receptionist';await assert.rejects(()=>run('procedureTimingModeChanged("false")'),/Clinical access/);setSelected([9]);await run('procedureTimingSelectionChanged()');assert.equal(fields.time_locked.value,'true');assert.equal(fields.pattern.value,base.pattern);
});
test('timing lock defaults and persisted values survive assignment forms, serialization, pins, and history',()=>{
 const {ctx,run}=harness();assert.equal(run('appointmentFormValues({}).time_locked'),true);assert.equal(run('appointmentFormValues({time_locked:"false"}).time_locked'),false);assert.match(run('providerTimeFields({time_locked:false})'),/name="time_locked" value="false"/);assert.match(run('providerTimeFields({})'),/name="time_locked" value="true"/);
 Object.assign(ctx,{act:()=>{},attendanceRole:()=>true,confirmationQueueOpen:false,queuedSlotSearch:null,queuedSlotRequest:0});vm.runInContext(source.slice(source.indexOf('let schedulingPins='),source.indexOf("document.addEventListener('dragstart'")),ctx);assert.equal(run('pinSnapshot({time_locked:false}).time_locked'),false);assert.equal(run('pinSnapshot({}).time_locked'),true);assert.match(run('pinAssignmentDetails({time_locked:false})'),/Automatic from procedures/);
 vm.runInContext(source.slice(source.indexOf('function renderVisitChanges('),source.indexOf('\nconst rescheduleReloadBaseAct=')),ctx);assert.match(run('renderVisitChanges({changes:{appointment_id:1,events:[{kind:"edit",before:{time_locked:true},after:{time_locked:false}}]}})'),/Timing mode:<\/b> Locked \/ manual → Automatic from procedures/);
});
test('a saved automatic visit with changed timing and no procedures stays locked when unlocking is not calculable',async()=>{
 const {run,fields,section,setSelected,calls,result}=harness({time_locked:'false'});section.dataset.savedVisit='true';setSelected([]);run('initializeProcedureTimingForm()');fields.end.value='2026-10-13T09:40';fields.pattern.value='XXXXXXXX';fields.pattern_secondary.value='//XX////';run('lockCurrentProcedureTiming()');await run('procedureTimingModeChanged("false")');assert.equal(fields.time_locked.value,'true');assert.equal(fields.end.value,'2026-10-13T09:40');assert.equal(calls.length,0);assert.match(result.innerHTML,/No procedures are selected to recalculate the changed timing/);run('validateProcedureTimingDraft()');
});
test('removing all procedures after automatic shortening of a saved visit locks the retained timing',async()=>{
 const {ctx,run,fields,section,setSelected,result}=harness({time_locked:'false'});section.dataset.savedVisit='true';run('initializeProcedureTimingForm()');ctx.api=async()=>({...quote,procedure_ids:[9],duration_minutes:10,pattern:'XX'});setSelected([9]);await run('procedureTimingSelectionChanged()');assert.equal(fields.end.value,'2026-10-13T09:10');setSelected([]);await run('procedureTimingSelectionChanged()');assert.equal(fields.end.value,'2026-10-13T09:10');assert.equal(fields.time_locked.value,'true');assert.equal(fields.timing_token.value,'');assert.match(result.innerHTML,/No procedures are selected to recalculate the changed timing/);run('validateProcedureTimingDraft()');
 const unchanged=harness({time_locked:'false'});unchanged.section.dataset.savedVisit='true';unchanged.setSelected([]);unchanged.run('initializeProcedureTimingForm()');await unchanged.run('procedureTimingModeChanged("false")');assert.equal(unchanged.fields.time_locked.value,'false');unchanged.run('validateProcedureTimingDraft()');
});
test('queue booking start-only changes retain saved mode, while nonclinical selection can lock without a preview section',async()=>{
 const {ctx,run,fields,setSelected}=harness({time_locked:'false',end:null,duration_minutes:'30'});run('manualTimingInputChanged("start")');assert.equal(fields.time_locked.value,'false');
 ctx.window.enamelStaff.role='receptionist';const oldQuery=ctx.document.querySelector;ctx.document.querySelector=selector=>selector==='#fields [data-procedure-timing-preview]'?null:oldQuery(selector);setSelected([9]);await run('procedureTimingSelectionChanged()');assert.equal(fields.time_locked.value,'true');assert.equal(fields.pattern.value,base.pattern);
});

test('reopening visits preserves saved selected-procedure order for both appointment and queue checkboxes',()=>{
 const {ctx,run}=harness();ctx.money=()=>'';ctx.state.procedures=[{id:3,patient_id:7,status:'planned',description:'Three'},{id:9,patient_id:7,status:'accepted',description:'Nine'},{id:6,patient_id:7,status:'planned',description:'Six'}];
 vm.runInContext(source.slice(source.indexOf('function orderSelectedProcedures('),source.indexOf("document.addEventListener('change',e=>{if(e.target.name==='patient_id'")),ctx);
 vm.runInContext(source.slice(source.indexOf('function queuedProcedures('),source.indexOf('function queueProcedureSelection(')),ctx);
 for(const expression of ['appointmentProcedures(7,[9,3])','queuedProcedures(7,[9,3])']){const html=run(expression);assert.ok(html.indexOf('value="9"')<html.indexOf('value="3"'));assert.ok(html.indexOf('value="3"')<html.indexOf('value="6"'))}
 assert.deepEqual(ctx.state.procedures.map(p=>p.id),[3,9,6]);
});
test('provider timing Manage editor publishes overrides, explicit unknown, and inherit revisions with stale guards',async()=>{
 const {ctx,run,calls,form}=catalogHarness();ctx.state.providers=[{id:1,name:'Dr A'},{id:2,name:'Hyg B'}];ctx.state.provider_timing_versions=[];
 await run('act("provider-timing-new")');assert.match(ctx.formHtml,/Timing source/);assert.match(ctx.formHtml,/blank pattern records timing as unknown/);
 await ctx.submitForm({provider_id:'1',code:' fix ',timing_source:'override',time_pattern:'/XXX/',reason:'Measured workflow'});assert.deepEqual(calls[0].body,{provider_id:1,code:'FIX',time_pattern:'/XXX/',expected_version_id:null,reason:'Measured workflow'});
 ctx.state.provider_timing_versions=[{id:11,provider_id:1,code:'FIX',time_pattern:'/XXX/',revision:1,reason:'Measured workflow'}];await run('act("provider-timing-edit:11")');form.elements.timing_source.value='inherit';form.elements.timing_source.change();assert.equal(form.elements.time_pattern.disabled,true);
 await ctx.submitForm({provider_id:'1',code:'FIX',timing_source:'inherit',reason:'Use saved base'});assert.equal(calls[1].body.time_pattern,null);assert.equal(calls[1].body.expected_version_id,11);
 await ctx.submitForm({provider_id:'1',code:'FIX',timing_source:'override',time_pattern:'',reason:'Unknown currently'});assert.equal(calls[2].body.time_pattern,'');
 ctx.state.provider_timing_versions.push({id:12,provider_id:1,code:'FIX',time_pattern:null,revision:2});assert.throws(()=>ctx.submitForm({provider_id:'1',code:'FIX',timing_source:'override',time_pattern:'X',reason:'Old draft'}),/Reopen its latest revision/);
 const html=run('providerTimingPanel()');assert.match(html,/Use saved procedure timing/);assert.match(html,/Revision 2/);assert.match(html,/Measured workflow/);
 ctx.window.enamelStaff.role='clinician';assert.doesNotMatch(run('providerTimingPanel()'),/data-action="provider-timing-edit:|Add provider timing/);await run('act("provider-timing-new")');assert.equal(calls.length,3);
});
test('catalog and manual treatment hygiene flags are explicit, catalog-controlled at creation, and guarded during edits',async()=>{
 const {ctx,run,calls,form}=catalogHarness();ctx.state.procedure_catalog_versions[0].is_hygiene=true;
 await run('act("catalog-edit:8")');await ctx.submitForm({code:'FIX',description:'Repair',category:'',medical_code:'',time_pattern:'/XX/',is_hygiene:'true',active:'true',reason:'Reviewed'});assert.equal(calls[0].body.is_hygiene,true);
 await run('act("procedure")');form.elements.catalog_version_id.value='8';form.elements.catalog_version_id.change();assert.equal(form.elements.is_hygiene.value,'true');assert.equal(form.elements.is_hygiene.disabled,true);
 await ctx.submitForm({catalog_version_id:'8',code:'FIX',description:'Repair',medical_code:'',time_pattern:'/XX/',fee:'10',priority:'1',fee_mode:'manual'});assert.equal(calls[1].body.is_hygiene,true);
 form.elements.catalog_version_id.value='';form.elements.catalog_version_id.change();assert.equal(form.elements.is_hygiene.disabled,false);assert.equal(form.elements.is_hygiene.value,'false');await ctx.submitForm({code:'MAN',description:'Manual',medical_code:'',time_pattern:'XX',is_hygiene:'true',fee:'10',priority:'1',fee_mode:'manual'});assert.equal(calls[2].body.is_hygiene,true);
 await run('act("procedure-time:9")');assert.match(ctx.formHtml,/provider-specific override may supersede this base timing/);await ctx.submitForm({time_pattern:'X',is_hygiene:'true'});assert.equal(calls[3].body.is_hygiene,true);assert.deepEqual(calls[3].body.expected,ctx.state.procedures[0]);
});
test('preview sources identify resolved provider, effective override, saved base, and hygiene classification',async()=>{
 const {ctx,run,result}=harness();ctx.api=async()=>({...quote,sources:[{procedure_id:9,code:'CLEAN',status:'planned',is_hygiene:true,provider_id:2,provider_name:'<Hyg B>',source:'provider_override',override_version_id:12,override_revision:3,catalog_version_id:8,base_time_pattern:'/X/',time_pattern:'/XXX/'}]});await run('procedureTimingAction("procedure-timing-preview")');
 assert.match(result.innerHTML,/&lt;Hyg B&gt; · #2/);assert.match(result.innerHTML,/Provider override · revision 3 \(#12\)/);assert.match(result.innerHTML,/Saved base: \/X\//);assert.match(result.innerHTML,/Hygiene code/);assert.match(result.innerHTML,/25 min · \/XXX\//);assert.doesNotMatch(result.innerHTML,/<Hyg B>/);
 assert.match(run(`procedureTimingSourceLabel({provider_name:'Hyg B',source:'procedure_base',override_version_id:14,override_revision:4})`),/Saved procedure timing · inheritance setting · revision 4 \(#14\)/);
});
test('provider changes recalculate only unlocked clinical drafts and invalidate late responses',async()=>{
 const {ctx,run,fields,calls}=harness({time_locked:'false'});run('initializeProcedureTimingForm()');const pending=[];ctx.api=(path,body)=>new Promise(resolve=>{calls.push({path,body});pending.push(resolve)});
 fields.provider.value='Dr New';const first=run('procedureTimingProvidersChanged()');assert.equal(calls[0].body.provider,'Dr New');fields.secondary_provider.value='Hyg New';const second=run('procedureTimingProvidersChanged()');assert.equal(calls[1].body.secondary_provider,'Hyg New');
 pending[1]({...quote,pattern:'XXX',duration_minutes:15,expected_token:'new-provider'});await second;pending[0]({...quote,pattern:'X',duration_minutes:5,expected_token:'old-provider'});await first;assert.equal(fields.pattern.value,'XXX');assert.equal(fields.timing_token.value,'new-provider');
 await run('procedureTimingModeChanged("true")');fields.provider.value='Dr Locked';await run('procedureTimingProvidersChanged()');assert.equal(calls.length,2);assert.equal(fields.pattern.value,'XXX');assert.equal(fields.time_locked.value,'true');assert.equal(fields.timing_token.value,'');
});
test('transfer forms and nonclinical provider changes lock retained timing without recalculation',async()=>{
 for(const role of ['admin','receptionist']){
  const {ctx,run,fields,calls}=harness({time_locked:'false'});ctx.window.enamelStaff.role=role;const previous=ctx.document.querySelector;ctx.document.querySelector=selector=>selector==='#fields [data-procedure-timing-preview]'?null:previous(selector);fields.provider.value='Other provider';await run('procedureTimingProvidersChanged()');assert.equal(fields.time_locked.value,'true');assert.equal(fields.pattern.value,base.pattern);assert.equal(calls.length,0);
 }
});
test('queue wildcard slots use each result lock flag instead of the shared queue assignment',async()=>{
 const {ctx,run,calls}=harness();const patientSelect={value:''};const oldQuery=ctx.document.querySelector;ctx.document.querySelector=selector=>selector==='#patient-select'?patientSelect:oldQuery(selector);Object.assign(ctx,{act:async()=>{},show:(title,html,save)=>{ctx.submitForm=save},localStorage:{setItem(){}},load:async()=>{},notify(){}});ctx.state.appointment_queue=[{id:44,patient_id:7,revision:1,duration_minutes:30,provider:'Dr A',secondary_provider:'Hyg B',pattern:'XXXXXX',pattern_secondary:'//XX//',time_locked:false}];
 vm.runInContext(source.slice(source.indexOf('let queuedSlotSearch='),source.indexOf('let confirmationQueueOpen=')),ctx);ctx.fetch=async()=>({ok:true,json:async()=>({entry:ctx.state.appointment_queue[0],total:1,offset:0,slots:[{start:'2026-10-13T10:00',end:'2026-10-13T10:30',provider:'Dr Other',secondary_provider:'Hyg B',operatory:'Room 2',time_locked:true}]})});
 await run('act("queue-find:44")');await ctx.submitForm({...base,time_locked:'false',provider:'',date_from:'2026-10-13',date_to:'2026-10-13'});assert.match(run('queuedSlotPage(queuedSlotSearch)'),/Timing: Locked \/ manual/);ctx.api=async(path,body)=>{calls.push({path,body});return {appointment:{start:'2026-10-13T10:00'}}};await run('act("queue-slot-book:0")');assert.equal(calls[0].body.time_locked,true);assert.equal(calls[0].body.provider,'Dr Other');
});
