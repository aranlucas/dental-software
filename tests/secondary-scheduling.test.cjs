const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const vm=require('node:vm');
const source=fs.readFileSync('static/app.js','utf8');
const appointment={id:31,patient_id:7,start:'2026-10-13T09:00',end:'2026-10-13T10:00',provider:'Dr A',secondary_provider:'Hyg B',operatory:'Dentist A',is_hygiene:false,is_mirrored:true,status:'scheduled',reason:'Cleaning'};
const operatories=[
 {id:1,name:'Dentist A',provider:'Dr A'},
 {id:2,name:'Hygiene B',is_hygiene:true,secondary_provider:'Hyg B'},
 {id:3,name:'Dentist B',provider:'Hyg B'},
 {id:4,name:'Dentist A overflow',provider:'Dr A'},
 {id:5,name:'Wrong hygiene',is_hygiene:true,secondary_provider:'Dr C'},
 {id:6,name:'Inactive',provider:'Hyg B',active:false}
];
function context(appointments=[appointment],ops=operatories){
 const callbacks={},ctx=vm.createContext({state:{appointments,operatories:ops,patients:[{id:7,name:'Alex Patient'}],providers:[]},day:'2026-10-13',localDate:()=> '2026-10-13',window:{addEventListener:(event,callback)=>{callbacks[event]=callback}},document:{querySelector:()=>null},patient:()=>({id:7,name:'Alex Patient'}),date:s=>s});
 vm.runInContext(source.slice(source.indexOf('const $='),source.indexOf('const tabs=')),ctx);
 vm.runInContext(source.slice(source.indexOf('function btn('),source.indexOf('const patientTabs=')),ctx);
 vm.runInContext(source.slice(source.indexOf('const field='),source.indexOf('const patientField=')),ctx);
 vm.runInContext('const views={'+source.slice(source.indexOf('Schedule(appointments='),source.indexOf('\nPatients(){'))+'};',ctx);
 vm.runInContext(source.slice(source.indexOf("let scheduleMode='day'"),source.indexOf('\nconst priorManage=')),ctx);
 return {ctx,run:expression=>vm.runInContext(expression,ctx),logout:()=>callbacks['enamel-logout']()};
}
function mirrorNames(run,options={}){return JSON.parse(run(`JSON.stringify(mirroredAppointmentVisits(state.appointments,state.operatories,${JSON.stringify(options)}).map(x=>x.operatory))`));}
test('dentist appointments mirror into matching hygiene or second-dentist rooms; hygiene appointments mirror into primary-dentist rooms',()=>{
 const dentist=context();assert.deepEqual(mirrorNames(dentist.run),['Dentist B','Hygiene B']);
 const hygiene=context([{...appointment,is_hygiene:true,operatory:'Hygiene B'}]);assert.deepEqual(mirrorNames(hygiene.run),['Dentist A','Dentist A overflow']);
 for(const a of [{...appointment,is_hygiene:true},{...appointment,provider:'Wrong'},{...appointment,is_mirrored:false},{...appointment,secondary_provider:''},{...appointment,operatory:'Unknown'}])assert.deepEqual(mirrorNames(context([a]).run),[]);
 assert.deepEqual(mirrorNames(context([appointment],operatories.map(op=>op.id===1?{...op,active:false}:op)).run),[]);
});
test('mirror filtering uses the target room and represented provider and never mutates or duplicates original visits',()=>{
 const records=structuredClone([appointment]),ops=structuredClone(operatories);ops.push({...ops[1],id:77});
 for(const record of records)Object.freeze(record);Object.freeze(records);
 const before=JSON.stringify({records,ops}),{run}=context(records,ops);
 assert.deepEqual(mirrorNames(run,{room:'Hygiene B',provider:'Hyg B'}),['Hygiene B']);
 assert.deepEqual(mirrorNames(run,{room:'Dentist A'}),[]);
 assert.deepEqual(mirrorNames(run,{provider:'Dr A'}),[]);
 assert.deepEqual(mirrorNames(run,{from:'2026-10-14',to:'2026-10-20'}),[]);
 assert.equal(run("mirroredAppointmentVisits(state.appointments,state.operatories).every(x=>x.appointment===state.appointments[0])"),true);
 assert.equal(JSON.stringify({records,ops}),before);
 assert.equal(run('state.appointments.length'),1);
});
test('day and week rendering include either assigned provider, preserve appointment counts and offer only original mirror actions',()=>{
 const {run,logout}=context(),before=run('JSON.stringify(state)');
 const html=run("scheduleProvider='Hyg B';views.Schedule()");
 assert.match(html,/<small>Appointments today<\/small><strong>1<\/strong>/);
 assert.match(html,/Second provider: Hyg B/);
 assert.match(html,/Actual room \/ status/);
 const mirrorHtml=run("mirroredSchedulePanel(state.appointments,'2026-10-13','2026-10-13')");
 assert.match(mirrorHtml,/data-action="reschedule:31"/);
 assert.match(mirrorHtml,/data-action="patient:7"/);
 assert.doesNotMatch(mirrorHtml,/data-appointment=|data-confirmation=|data-action="complete:/);
 assert.equal(run('JSON.stringify(state)'),before);
 assert.equal((html.match(/data-appointment="31"/g)||[]).length,1);
 assert.match(run("scheduleMode='week';views.Schedule()"),/Second provider: Hyg B/);
 assert.equal(run('day'),'2026-10-13');
 assert.match(run("scheduleRoom='Hygiene B';scheduleMode='day';views.Schedule()"),/<small>Appointments today<\/small><strong>0<\/strong>/);
 assert.equal(run("scheduleShowMirrors=false;mirroredSchedulePanel(state.appointments,day,day)"),'');
 logout();assert.equal(run('scheduleShowMirrors'),true);assert.equal(run('scheduleProvider'),'');assert.equal(run('scheduleRoom'),'');
});
test('provider filtering includes retained second providers and display escapes patient, reason and room values',()=>{
 const a={...appointment,provider:'<Dr>',secondary_provider:'<Hyg>',reason:'<script>bad</script>',operatory:'<Source>'},ops=[{name:'<Source>',provider:'<Dr>'},{name:'<Target>',is_hygiene:true,secondary_provider:'<Hyg>'}];
 const {run,ctx}=context([a],ops);ctx.patient=()=>({name:'<Patient>'});
 assert.equal(run("appointmentProviderMatches(state.appointments[0],'<Dr>')"),true);
 assert.equal(run("appointmentProviderMatches(state.appointments[0],'<Hyg>')"),true);
 assert.equal(run("appointmentProviderMatches(state.appointments[0],'Other')"),false);
 const html=run("mirroredSchedulePanel(state.appointments,day,day)+catalogFilter('providers','schedule-provider','Providers','<Hyg>')+appointmentProviders(state.appointments[0])");
 for(const text of ['Patient','Target','Source','Dr','Hyg'])assert.ok(html.includes(`&lt;${text}&gt;`));
 assert.match(html,/&lt;script&gt;bad&lt;\/script&gt;/);assert.doesNotMatch(html,/<script>|<Patient>|<Target>|<Source>|<Dr>|<Hyg>/);
 assert.match(html,/value="&lt;Hyg&gt;" selected/);
});
test('assignment forms retain optional second provider, explicit booleans and operatory defaults',()=>{
 const {run}=context();
 assert.equal(run("appointmentFormValues({is_hygiene:'false',is_mirrored:'true'}).is_hygiene"),false);
 assert.equal(run("appointmentFormValues({is_hygiene:'false',is_mirrored:'true'}).is_mirrored"),true);
 assert.equal(run("appointmentFormValues({}).secondary_provider"),'');
 const html=run('appointmentAssignmentFields(state.appointments[0])');
 for(const name of ['provider','secondary_provider','operatory','is_hygiene','is_mirrored'])assert.ok(html.includes(`name="${name}"`),name);
 assert.match(html,/data-action="appointment-room-defaults"/);
 assert.match(html,/name="secondary_provider"><option value="">Unassigned<\/option>/);
 assert.match(html,/name="is_mirrored"><option value="false" >No<\/option><option value="true" selected>Yes/);
 assert.match(run('operatoryAssignmentFields(state.operatories[1])'),/name="is_hygiene"><option value="false" >No<\/option><option value="true" selected>Yes/);
});
test('readonly staff may toggle mirror visibility and open patients but cannot edit assignments or original visits',()=>{
 const actions=['schedule-toggle-mirrors','patient:7','reschedule:31','appointment-room-defaults','setup-operatory-edit:1'];
 const buttons=actions.map(action=>({dataset:{action},hidden:false}));
 const ctx=vm.createContext({document:{querySelectorAll:selector=>selector==='[data-action]'?buttons:[]}});
 vm.runInContext(source.slice(source.indexOf('function applyRoleControls('),source.indexOf('const roleChartBase=')),ctx);
 vm.runInContext("applyRoleControls('read_only')",ctx);
 assert.deepEqual(buttons.map(b=>b.hidden),[false,false,true,true,true]);
});
function forms(){
 const fixture=context(),{ctx,run}=fixture,calls=[],elements=new Map();
 Object.assign(ctx,{patientId:7,tab:'Schedule',submitForm:null,current:()=>ctx.state.patients[0],notify:error=>{if(error?.message)throw error},patientField:()=>'',appointmentProcedures:()=>'',appointmentSelection:()=>[99],queuedProcedures:()=>'',queueProcedureSelection:()=>[99],localStorage:{setItem:()=>{}},load:async()=>{},render:()=>{},URLSearchParams,api:async(path,body,method='POST')=>{calls.push({path,body:structuredClone(body),method});return {appointment:{start:appointment.start}}},show:(title,html,save)=>{ctx.submitForm=save},Option:function(text,value){this.value=value;this.text=text}});
 ctx.window.enamelSessionEpoch=1;
 ctx.document.querySelector=selector=>{if(!elements.has(selector))elements.set(selector,{value:'',innerHTML:'',close(){},options:[],add(option){this.options.push(option)}});return elements.get(selector)};
 ctx.document.querySelectorAll=()=>[];
 vm.runInContext(source.slice(source.indexOf('function selectField('),source.indexOf('function extendedPatientFields(')),ctx);
 vm.runInContext(source.slice(source.indexOf('async function act(action)'),source.indexOf("document.addEventListener('click'")),ctx);
 return {...fixture,calls,elements};
}
test('appointment creation and guarded reschedule submit second assignment and real booleans',async()=>{
 const {ctx,run,calls}=forms(),input={patient_id:'7',start:appointment.start,end:appointment.end,reason:'Visit',provider:'Dr A',secondary_provider:'Hyg B',operatory:'Hygiene B',is_hygiene:'true',is_mirrored:'false'};
 await run("act('appointment')");await ctx.submitForm(input);
 assert.equal(calls[0].path,'appointments');assert.equal(calls[0].body.secondary_provider,'Hyg B');assert.equal(calls[0].body.is_hygiene,true);assert.equal(calls[0].body.is_mirrored,false);
 await run("act('reschedule:31')");await ctx.submitForm({...input,is_mirrored:'true'});
 assert.equal(calls[1].path,'appointments/31/edit');assert.equal(calls[1].body.is_mirrored,true);assert.deepEqual(calls[1].body.expected_appointment,appointment);
});
test('queued visit creation, edit and manual booking retain second assignment and flags',async()=>{
 const {ctx,run,calls}=forms();ctx.state.appointment_queue=[{...appointment,id:44,revision:2,duration_minutes:60,priority:'normal'}];
 vm.runInContext(source.slice(source.indexOf('const queueBaseAct=act;'),source.indexOf('let queuedSlotSearch=')),ctx);
 const input={patient_id:'7',reason:'Cleaning',duration_minutes:'60',provider:'Dr A',secondary_provider:'Hyg B',operatory:'Hygiene B',priority:'normal',is_hygiene:'true',is_mirrored:'false',start:appointment.start};
 for(const action of ['queue-create','queue-edit:44','queue-book:44']){await run(`act('${action}')`);await ctx.submitForm(input)}
 assert.deepEqual(calls.map(x=>x.path),['appointment-queue','appointment-queue/44','appointment-queue/44/book']);
 for(const call of calls){const body=call.body.details||call.body;assert.equal(body.secondary_provider,'Hyg B');assert.equal(body.is_hygiene,true);assert.equal(body.is_mirrored,false)}
 assert.equal(calls[1].body.revision,2);assert.equal(calls[2].body.revision,2);
});
test('standalone availability searches both providers with hygiene occupancy and pre-fills all booking assignments',async()=>{
 const {ctx,run,elements}=forms();let requested;
 vm.runInContext(source.slice(source.indexOf('const schedulingBaseAct=act;'),source.indexOf("document.addEventListener('change',async e=>{if(e.target.id==='schedule-provider')")),ctx);
 ctx.fetch=async url=>{requested=new URL(url,'http://localhost').searchParams;return {ok:true,json:async()=>({total:1,slots:[{...appointment,is_hygiene:true}]})}};
 await run("act('availability')");await ctx.submitForm({patient_id:'7',provider:'Dr A',secondary_provider:'Hyg B',operatory:'Hygiene B',date_from:'2026-10-13',date_to:'2026-10-13',duration_minutes:'60',is_hygiene:'true',is_mirrored:'true'});
 assert.equal(requested.get('secondary_provider'),'Hyg B');assert.equal(requested.get('is_hygiene'),'true');assert.equal(requested.has('is_mirrored'),false);
 await run("act('book-slot:0:7')");
 for(const [name,value]of Object.entries({secondary_provider:'Hyg B',is_hygiene:'true',is_mirrored:'true'}))assert.equal(elements.get(`#fields [name=${name}]`).value,value);
});
test('queue search sends assignment overrides and books the effective flags returned with the result',async()=>{
 const {ctx,run,calls}=forms();ctx.state.appointment_queue=[{...appointment,id:44,revision:2,duration_minutes:60,priority:'normal'}];let requested;
 vm.runInContext(source.slice(source.indexOf('let queuedSlotSearch='),source.indexOf('let confirmationQueueOpen=')),ctx);
 ctx.fetch=async url=>{requested=new URL(url,'http://localhost').searchParams;return {ok:true,json:async()=>({entry:{...ctx.state.appointment_queue[0],is_hygiene:false,is_mirrored:false},total:1,offset:0,slots:[{...appointment,secondary_provider:'Hyg B'}]})}};
 await run("act('queue-find:44')");await ctx.submitForm({provider:'Dr A',secondary_provider:'Hyg B',operatory:'Hygiene B',date_from:'2026-10-13',date_to:'2026-10-13',is_hygiene:'true',is_mirrored:'true'});
 assert.equal(requested.get('secondary_provider'),'Hyg B');assert.equal(requested.get('is_hygiene'),'true');assert.equal(requested.get('is_mirrored'),'true');
 await run("act('queue-slot-book:0')");
 assert.equal(calls[0].path,'appointment-queue/44/book');assert.equal(calls[0].body.secondary_provider,'Hyg B');assert.equal(calls[0].body.is_hygiene,false);assert.equal(calls[0].body.is_mirrored,false);
});
test('stale pin review preserves and shows second-provider and role changes before accepting the newer revision',async()=>{
 const {ctx,run,calls}=forms();let review;
 Object.assign(ctx,{attendanceRole:()=>true,queuedSlotSearch:null,queuedSlotRequest:0,confirmationQueueOpen:false,show:(title,html,save)=>{review=html;ctx.submitForm=save}});
 ctx.state.appointment_queue=[{...appointment,id:44,revision:1,status:'planned',duration_minutes:60,secondary_provider:'<Hyg B>',is_hygiene:true,is_mirrored:true,operatory:'<Room>'}];
 vm.runInContext(source.slice(source.indexOf('let schedulingPins='),source.indexOf("document.addEventListener('dragstart'")),ctx);
 await run("act('pin-add:44')");
 const first=run('pinboardPanel()');
 assert.match(first,/Second provider: &lt;Hyg B&gt;/);
 assert.match(first,/Hygiene visit: Yes · Mirroring: Enabled/);
 assert.match(first,/Room: &lt;Room&gt;/);
 assert.doesNotMatch(first,/<Hyg B>|<Room>/);
 ctx.state.appointment_queue[0]={...ctx.state.appointment_queue[0],revision:2,secondary_provider:'<Hyg C>',is_hygiene:false,is_mirrored:false};
 assert.equal(run('pinIsCurrent(schedulingPins[0])'),false);
 const stale=run('pinboardPanel()');
 assert.match(stale,/Second provider: &lt;Hyg B&gt;/);
 assert.match(stale,/This plan changed after it was pinned/);
 assert.match(stale,/draggable="false"/);
 await run("act('pin-review:44')");
 assert.match(review,/<b>Pinned<\/b>[\s\S]*Second provider: &lt;Hyg B&gt;[\s\S]*Hygiene visit: Yes · Mirroring: Enabled/);
 assert.match(review,/<b>Latest<\/b>[\s\S]*Second provider: &lt;Hyg C&gt;[\s\S]*Hygiene visit: No · Mirroring: Disabled/);
 assert.doesNotMatch(review,/<Hyg B>|<Hyg C>|<Room>/);
 await ctx.submitForm({});
 assert.equal(run('pinIsCurrent(schedulingPins[0])'),true);
 assert.equal(run('schedulingPins[0].secondary_provider'),'<Hyg C>');
 assert.equal(run('schedulingPins[0].is_hygiene'),false);
 assert.equal(run('schedulingPins[0].is_mirrored'),false);
 assert.match(run('pinboardPanel()'),/Second provider: &lt;Hyg C&gt;[\s\S]*Hygiene visit: No · Mirroring: Disabled/);
 assert.equal(calls.length,0,'Pin review must not book a visit or mutate the backend');
 assert.equal(run('pinSnapshot({}).secondary_provider'),'');
 assert.equal(run('pinSnapshot({}).is_hygiene'),false);
 assert.equal(run('pinSnapshot({}).is_mirrored'),false);
});
