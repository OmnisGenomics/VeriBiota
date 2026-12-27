"""Offline Chromium checks for VERIBIOTA-062. Set CHROME_BIN to override.
Use --playwright and Python Playwright for browser builds without --dump-dom.
"""
from pathlib import Path
import os,shutil,subprocess,tempfile,sys

test = r"""<script>
(function(){
const check=(ok,msg)=>{if(!ok)throw new Error(msg)};
const change=(id,v)=>{if($(id).value===String(v))return;$(id).value=v;$(id).dispatchEvent(new Event("change"))};
const rows=id=>$(id).rows.length;
const content=(id,i,j)=>$(id).rows[i].cells[j].textContent;
const q=(x,h,d=3)=>Number(x.toFixed(d))===h&&x!==h?(x<h?'<':'>')+h+'%':x.toFixed(d)+'%';
const pp=x=>x==null?'—':(x>=.0005?'+':'')+(Math.abs(x)<.0005?0:x).toFixed(3);
const commas=x=>Number(x).toLocaleString('en-US');
const widths=()=>check(document.documentElement.scrollWidth<=innerWidth+1,'page width');
check(D.cells.length===1344&&D.panels.length===48&&D.shapes.length===28,"primary data");
check(D.byjob.length===3360&&D.positions.length===144,"sensitivity data");
const misses=D.cells.filter(r=>r.mode==='Fused'&&!r.passed);
check(rows('cpuGroups')===6&&rows('score')===6&&rows('failed')===misses.length,"primary rows");
check($('headline').textContent.includes((168-misses.length)+' of 168'),'pass count');
check($('missbox').hidden===(misses.length===0),'misses visibility');
check($('links').querySelectorAll('a').length===6,'source links');
for(const name of ['valid','rejected','bitwise'])check($('audit').textContent.includes(commas(D.totals[name])),'audit totals');
const panels=['Linux A','Linux B','Linux C','Windows A','Windows B','Windows C'];
for(const [i,p] of panels.entries()){
 const v=D.panels.find(r=>r.panel===p&&r.mode==='Fused');
 for(const [k,size] of ['small','midsize','large'].entries())check(content('cpuGroups',i,k+1)===Number(D.cpu_groups.find(r=>r.panel===p&&r.group===size).saving_pct).toFixed(2)+'%','CPU by size');
 check(content('score',i,0)===p&&content('score',i,1)===v.passed+'/28'&&content('score',i,2)===q(v.median,5)&&content('score',i,3)===q(v.p95,10)&&content('score',i,4)===q(v.saving,22,2)&&content('score',i,5)===v.jobs+'/10','panel metrics');
}
check(D.primary==='Fused'&&$('mode').value==='Fused'&&$('measure').value==='p95','primary selection');
check(D.audits.length===36&&rows('verified')===6&&rows('policies')===8,'policy tables');
const source='https://github.com/OmnisGenomics/VeriBiota/';
const urls=['commit/'+D.commit,...D.runs.map(x=>'actions/runs/'+x),'commit/'+D.studyPin,'actions/runs/'+D.studyRun];
check([...document.querySelectorAll('#links a')].every((a,i)=>a.href===source+urls[i]&&!a.href.includes('undefined')),'source URLs');
check([...document.querySelectorAll('nav a')].every(a=>document.querySelector(a.hash)),'section links');
const sum=(list,k)=>list.reduce((n,a)=>n+Number(a[k]),0);
for(const [i,m] of ['Fused','Wide','FusedBoth','Both','Spin','Immediate','Duplicate','Solver'].entries()){
 const a=D.panels.filter(r=>r.mode===m);
 check(content('policies',i,0)===m&&content('policies',i,1)===sum(a,'passed')+'/168'&&content('policies',i,5)===sum(a,'cpu_pass')+'/6','policy result');
 if(i<6)for(const [j,k] of ['valid','rejected','bitwise'].entries()){
  const v=sum(D.audits.filter(r=>r.mode===m),k);
  check(content('verified',i,j+1)===commas(v),'policy audit');
 }
}
for(const b of document.querySelectorAll('[data-mode]')){
 b.click();
 check($('mode').value===b.dataset.mode&&$('measure').value==='p95','policy navigation');
}
check($('builds').textContent.includes(String(D.tests)+' Rust tests'),'tests');
check(D.modes.join(' ')==='Solver Duplicate Immediate Spin Wide Fused Both FusedBoth','mode order');
check(rows('cpuTotals')===6&&$('cpuChart').querySelectorAll('.bar').length===12,'CPU layout');
check(rows('fusionRows')===28&&rows('cohortTable')===6,'fusion layout');
const wk=[22,23];
const modes=['Wide','Fused'];
for(let i=0;i<28;i++){
 const v=D.fusion.find(r=>r.case===i);
 const z=D.shapes.find(r=>r.case===i);
 check(v.calls===5760&&v.rates===v.fused_rates&&v.hits===v.calls*v.per_run,'coverage');
 const expected=[String(i).padStart(2,'0'),z.shape,z.fields,v.fused_rates+' / '+v.rates,commas(v.per_run),commas(v.hits)];
 check(expected.every((x,j)=>content('fusionRows',i,j)===String(x)),'fusion row '+i);
}
const frows=D.cells.filter(x=>x.mode==='Fused'),wrows=D.cells.filter(x=>x.mode==='Wide');
const lowerCount=frows.filter(x=>x.p95<wrows.find(y=>x.case===y.case&&x.panel===y.panel).p95).length;
const tiles=[sum(D.fusion,'covered')+' / 28',lowerCount+' / 168',sum(wrows,'passed')+' → '+sum(frows,'passed'),commas(sum(wrows,'late'))+' → '+commas(sum(frows,'late'))];
check(tiles.every((x,j)=>$('pairStats').querySelectorAll('b')[j].textContent===x),'fusion totals');
let compared=0;
for(const [i,p] of panels.entries()){
 const chart=$('cpuChart').children[i];
 const w=D.panels.find(r=>r.panel===p&&r.mode==='Wide');
 const f=D.panels.find(r=>r.panel===p&&r.mode==='Fused');
 const sec=x=>(x/1e9).toFixed(3)+' s';
 check([p,sec(f.immediate_ns),sec(w.cpu_ns),sec(f.cpu_ns),pp(f.saving-w.saving)+' pp',f.jobs+' / 10'].every((x,j)=>content('cpuTotals',i,j)===x),'CPU table');
 for(const [j,v] of [w,f].entries()){
  const b=chart.querySelectorAll('.bar')[j];
  check(b.textContent===q(v.saving,22,2)&&b.dataset.name===v.mode,'CPU bar');
 }
 const grp=D.cpu_groups.find(r=>r.group==='all'&&r.panel===p);
 check(content('cpuGroups',i,4)===(100*grp.fused_zero/grp.calls).toFixed(2)+'%','zero counters');
 const all=m=>D.cells.filter(x=>x.panel===p&&x.mode===m).sort((a,b)=>a.case-b.case);
 const a=all('Wide'),b=all('Fused');
 const up=a.filter((r,c)=>!r.passed&&b[c].passed).length,down=a.filter((r,c)=>r.passed&&!b[c].passed).length;
 const summary=[p,w.passed+'/28',f.passed+'/28',up,down,commas(sum(a,'late')),commas(sum(b,'late')),a.filter((r,c)=>r.p95>b[c].p95).length+'/28'];
 check(summary.every((x,j)=>content('cohortTable',i,j)===String(x)),'panel comparison');
 const button=document.querySelectorAll('[data-panelpick]')[i];
 button.click();
 check(button.getAttribute('aria-pressed')==='true'&&button.textContent===p,'comparison panel');
 change('cohort','focus');change('ranking','case');
 check(rows('compareRows')===2&&wk.every((c,j)=>+content('compareRows',j,0)===c),'stress subset');
 change('cohort','changed');
 check($('compareRows').querySelectorAll('button').length===up+down,'changed subset');
 change('cohort','miss');
 check($('compareRows').querySelectorAll('button').length===a.filter((r,c)=>!r.passed||!b[c].passed).length,'misses subset');
 change('cohort','all');
 for(const k of ['median','p95','late','production','worker','handoff','cpu']){
  change('pairMeasure',k);
  check(rows('compareRows')===28,'all comparison rows');
  for(let c=0;c<28;c++){
   const g=D.cpu_groups.find(x=>x.panel===p&&+x.group===c);
   const ref=+g.immediate_ns;
   const h=k==='median'?5:k==='p95'?10:0;
   const val=(r,m)=>k==='cpu'?ref?100*(ref-g[m+'_ns'])/ref:null:h?r[k]:100*r[k]/r.n;
   const wide=val(a[c],'wide'),fused=val(b[c],'fused');
   const fmt=x=>x===null?'—':h?q(x,h,2):x.toFixed(2)+'%';
   check(+content('compareRows',c,0)===c&&content('compareRows',c,2)===fmt(wide)&&content('compareRows',c,3)===fmt(fused)&&content('compareRows',c,5)===pp(fused==null?null:fused-wide),'comparison row '+c+' '+p+' '+k);
   compared++;
  }
 }
 change('pairMeasure','p95');
 for(const kind of ['delta','improve','regress']){
  change('ranking',kind);
  const order=a.map((r,c)=>({c,x:kind==='delta'?Math.abs(r.p95-b[c].p95):kind==='improve'?r.p95-b[c].p95:b[c].p95-r.p95})).sort((u,v)=>v.x-u.x||u.c-v.c);
  check(order.every((r,i)=>r.c===+content('compareRows',i,0)),'comparison ranking');
 }
}
check(compared===1176,'comparison coverage');
change('ranking','case');change('cohort','focus');
$('compareRows').querySelectorAll('[data-jump]')[1].click();
check($('id').value==='23'&&$('mode').value==='Fused','comparison to grid');
$('fusionRows').querySelectorAll('[data-jump]')[8].click();
check($('id').value==='8'&&$('mode').value==='Fused','coverage to grid');
widths();
for(const button of document.querySelectorAll('[data-fail]')){
 button.click();check($('id').value===button.dataset.fail&&$('mode').value==='Fused','miss navigation');
}
let cellsSeen=0;
for(const m of ['Wide','FusedBoth','Both','Fused','Spin','Immediate','Duplicate','Solver']){
 change('mode',m);
 for(const k of ['p95','median']){
  change('measure',k);
  const buttons=[...document.querySelectorAll('[data-i]')];
  check(buttons.length===168,'workload grid');
  const expected=new Map(D.cells.filter(r=>r.mode===m).map(r=>[r.panel+' '+r.case,r]));
  for(const button of buttons){
   const v=expected.get(panels[+button.dataset.panel]+' '+button.dataset.i)[k],h=k==='median'?5:10;
   check(button.textContent===q(v,h,2).replace('%','')&&button.classList.contains('over')===(v>=h)&&button.classList.contains('near')===(v>=h*.9&&v<h),'workload cell');
   cellsSeen++;
  }
  buttons[0].click();
  check($('id').value==='0'&&document.querySelectorAll('.pick').length===6,'grid navigation');
  for(const id of (m==='Fused'&&k==='p95'?Array.from({length:28},(_,i)=>i):[0,8,23,24,27])){
   change('id',id);
   check(rows('detail')===6,'primary detail');
   check($('shapedetail').textContent.includes(commas(D.shapes.find(r=>r.case===id).values)+' values'),'shape');
   check(rows('omit')===Number(m==='Wide'||m==='Fused')*6,'omission view');
   const positions=D.positions.filter(r=>r.case===id&&r.mode===m);
   check($('pairs').querySelectorAll('tbody tr').length===(positions.length?6:0),'pairs');
   for(const [index,p] of panels.entries()){
    const v=expected.get(p+' '+id);
    check(content('detail',index,2)===q(v.p95,10,4)&&content('detail',index,4)===String(v.production),'workload detail');
    if(m==='Fused'){
      const timing=D.matched_groups.find(r=>r.group===String(id)&&r.panel===p);
      const rate=D.primary_contrasts.find(r=>r.group===String(id)&&r.panel===p);
      check(content('fixedStep',index,1)===commas(timing.n)&&content('fixedStep',index,2)===pp(+timing.residual_change_us)&&content('fixedStep',index,6)===pp(+timing.total_change_us),'fixed launch step');
      check(content('pairedRate',index,2)===String(v.late)&&content('pairedRate',index,3)===pp(+rate.late_change_pp),'paired late rate');
      const d=D.solver_sensitivity.find(r=>+r.case===id&&r.panel===p);
      const top=D.byjob.filter(r=>r.case===id&&r.panel===p&&r.mode==='Fused').sort((a,b)=>b.late-a.late||a.job-b.job).slice(0,3);
      check(content('references',index,1)===q(v.p95,10)&&content('references',index,3)===q(+d.mean_ref_p95,10),'reference sensitivity');
      check(content('references',index,6)===sum(top,'late')+' / '+v.late,'top three');
    }
    check($('referenceBox').hidden===(m!=='Fused'),'reference visibility');
    if(['Wide','Fused'].includes(m)){
      const jobs=D.byjob.filter(r=>r.case===id&&r.panel===p&&r.mode===m);
      const top=jobs.sort((x,y)=>y.late-x.late||x.job-y.job)[0];
      check(jobs.length===10&&content('omit',index,1)===String(top.job)&&content('omit',index,5)===q(top.omit_p95,10),'omission data');
    }
   }
   check($('diagnosticLink').hidden===(!wk.includes(id)),'diagnostic link visibility');
  }
 }
}
const systems=['Linux','Windows'],conditions=['Quiet','Worker','Producer'];
const line=(id,i,expected)=>check(expected.every((v,j)=>String(v)===content(id,i,j)),id+' row '+i);
const panelScore=(r,n)=>[r.passed+'/'+n,q(r.median,5),q(r.p95,10),q(r.saving,22,2),r.jobs+'/10',String(r.miss).trim().split(/ +/).join(', ')||'—'];
const actual=D.panels.filter(x=>x.mode==='Fused');
line('history',0,['061','4','112/112','1.762%','9.667%','24.40%']);
line('history',1,['062','6',sum(actual,'passed')+'/168',q(Math.max(...actual.map(x=>x.median)),5),q(Math.max(...actual.map(x=>x.p95)),10),q(Math.min(...actual.map(x=>x.saving)),22,2)]);
for(const [i,[label,data,n]] of [['Replication',D.panels,28],['Generalization',D.extraPanels,8],['Stress',D.stressPanels,2]].entries()){
 const set=data.filter(r=>r.mode==='Fused'),passed=sum(set,'passed'),cpu=sum(set,'cpu_pass');
 const links=document.querySelectorAll('#verdicts a');
 check(links.length===3&&links[i].textContent.includes(label)&&links[i].textContent.includes(passed+' / '+set.length*n)&&links[i].textContent.includes(cpu+' / '+set.length+' CPU')&&links[i].classList.contains('missed')===(passed<n*set.length||cpu<set.length),'summary '+label);
}
check(D.jobsensitivity.length===336,'whole-job estimates');
let resampled=0;
for(const m of modes){
 change('sensMode',m);
 change('sensScope','stress');change('sensMethod','boot');
 check(rows('sensRows')===12,'22 and 23 sensitivity');
 change('sensScope','weak');
 const ordered=D.jobsensitivity.filter(r=>r.mode===m).map(r=>+r.boot_share).sort((a,b)=>a-b);
 check(rows('sensRows')===10&&Array.from({length:10},(_,i)=>content('sensRows',i,6)===(100*ordered[i]).toFixed(2)+'%').every(Boolean),'lowest pass share');
 for(const which of ['boot','omit']){
  change('sensMethod',which);
  for(let c=0;c<28;c++){
   change('sensScope',c);
   check(rows('sensRows')===6,'one case across panels');
   for(const [i,p] of panels.entries()){
    const s=D.jobsensitivity.find(x=>x.mode===m&&x.panel===p&&+x.case===c);
    check(+s.n===960&&+s.draws===4000&&+s.omit_n===10&&+s.boot_share===s.boot_pass/s.draws,'resampling data');
    const low=q(+s[which+'_low'],10),high=q(+s[which+'_high'],10);
    const votes=which==='boot'?[s.boot_pass,s.draws]:[s.omit_pass,s.omit_n];
    const share=which==='boot'?100*s.boot_share:100*s.omit_pass/s.omit_n;
    line('sensRows',i,[String(c).padStart(2,'0'),p,q(+s.p95,10),'',low+' – '+high,commas(votes[0])+' / '+commas(votes[1]),share.toFixed(2)+'%']);
    const plot=$('sensRows').rows[i].querySelector('.estimate');
    check(plot&&parseFloat(plot.style.left)>=0&&parseFloat(plot.style.left)<=100,'sensitivity dot');
    resampled++;
   }
  }
 }
}
check(resampled===672,'bootstrap and omissions');
change('sensScope',22);change('sensMode','Fused');
$('sensRows').querySelector('button').click();
check($('id').value==='22'&&$('mode').value==='Fused','sensitivity to explorer');
$('toSensitivity').click();
check($('sensScope').value==='22'&&document.activeElement===$('sensitivity'),'explorer to sensitivity');
$('diagnosticLink').click();
check(document.activeElement===$('stress'),'explorer to stress');
check(D.extraShapes.length===8&&D.extraCells.length===32&&D.extraPanels.length===4,'generalization data');
check(D.stressPanels.length===12&&D.stress.length===24,'stress data');
check(D.stressContext.length===24,'stress comparisons');
check(D.loads.length===120,'load counters');
for(const os of ['Windows','Linux']){
 const active=D.loads.filter(r=>r.panel===os&&r.condition!=='Quiet');
 const zeros=active.filter(r=>r.competitor_cpu_ns===0).length;
 check(active.length===40&&active.every(r=>r.thread_work>0),'active groups');
 check($('loadClock').textContent.includes(os+' recorded zero process CPU in '+zeros+' of 40'),'counter note');
}
for(const [i,key] of ['extraTotals','stressTotals'].entries()){
 line('additionalAudit',i,[i?'Stress':'Generalization',...['valid','rejected','bitwise'].map(k=>commas(D[key][k]))]);
}
const metrics=['p95','median','late','production','worker','handoff','saving'];
const display=(r,k)=>k==='median'?q(+r[k],5,2):k.endsWith('p95')?q(+r[k],10,2):k==='saving'?(r[k]==null||r[k]===''?'—':(+r[k]).toFixed(2)+'%'):(100*r[k]/r.n).toFixed(2)+'%';
const verifyBar=(el,v,label)=>check(el&&el.textContent===v&&el.dataset.name===label,'bar for '+label+' expected '+v);
const values=r=>[q(r.median,5),q(r.p95,10),display(r,'saving'),commas(r.late)+' / '+commas(r.n),commas(r.production),commas(r.worker),commas(r.handoff)];
let genBars=0,stressBars=0;
for(const [i,p] of systems.entries()){
 change('extraSystem',p);
 for(const [j,m] of ['Fused','Wide'].entries()){
  const r=D.extraPanels.find(x=>x.panel===p&&x.mode===m);
  line('generalTable',2*i+j,[p,m,...panelScore(r,8)]);
 }
 for(const k of metrics){
  change('extraMetric',k);
  const chart=$('extraChart').querySelectorAll('.bar');
  check(chart.length===16,'transfer bar count');
  for(let j=0;j<16;j++){
   const m=modes[j%2],c=28+(j>>1);
   const r=D.extraCells.find(a=>a.panel===p&&a.mode===m&&+a.case===c);
   check(+r.n===960&&+r.production+(+r.handoff)+(+r.worker)===+r.late,'additional counts');
   verifyBar(chart[j],display(r,k),m);genBars++;
  }
  widths();
 }
}
for(let c=28;c<36;c++){
 $('extraChart').querySelector('[data-new="'+c+'"]').click();
 const z=D.extraShapes.find(r=>r.case===c);
 check(+$('extraID').value===c&&$('extraInfo').textContent.includes(z.shape.join(' × '))&&$('extraInfo').textContent.includes(z.fused_rates+' of '+z.rates),'new shape');
 check(z.formulas.every(s=>$('extraInfo').textContent.includes(s)),'formula labels');
 for(const [i,p] of systems.entries())for(const [j,m] of ['Fused','Wide'].entries()){
  const r=D.extraCells.find(a=>a.panel===p&&a.mode===m&&+a.case===c);
  line('extraDetail',2*i+j,[p,m,...values(r)]);
 }
}
for(const m of modes){
 change('stressPolicy',m);
 for(const [i,p] of systems.entries()){
  change('stressSystem',p);
  check(rows('stressContext')===6&&$('stressContextTitle').textContent.startsWith(p+' · '+m+' '),'stress comparison selection');
  for(const [j,cond] of conditions.entries()){
   const s=D.stressPanels.find(x=>x.panel===p&&x.condition===cond&&x.mode===m);
   line('stressScores',i*3+j,[p,cond,(+s.load_pct).toFixed(2)+'%',...panelScore(s,2)]);
   for(const [t,c] of wk.entries()){
    const r=D.stress.find(x=>x.panel===p&&+x.case===c&&x.mode===m&&x.condition===cond);
    check(+r.n===40960&&+r.production+(+r.handoff)+(+r.worker)===+r.late,'stress counts');
    if(!$('stressTiming').hidden)line('stressTimes',2*j+t,[cond,c,...[r.solver_us,r.solver_p95_us,r.elapsed_us,r.elapsed_p95_us].map(v=>(+v).toFixed(2)),commas(r.double_time),display(r,'saving'),(+r.outer_saving).toFixed(2)+'%']);
    const v=values(r);
    line('stressRows',2*j+t,[cond,c,v[0],v[1],q(r.early_p95,10),q(r.late_p95,10),...v.slice(2)]);
    const context=D.stressContext.find(x=>x.panel===p&&x.mode===m&&x.condition===cond&&+x.case===c);
    line('stressContext',2*j+t,[cond,c,q(+context.pair_p95,10),...[context.solver_repeat_p95,context.block_p95,context.pooled_wall_pct].map(x=>(+x).toFixed(3)+'%')]);
   }
  }
  for(const k of [...metrics,'early_p95','late_p95']){
   change('stressMetric',k);
   const chart=$('stressChart').querySelectorAll('.bar');
   check(chart.length===6,'stress chart size');
   for(const [j,b] of chart.entries()){
    const cond=conditions[j>>1],c=wk[j%2];
    const r=D.stress.find(x=>x.panel===p&&+x.case===c&&x.mode===m&&x.condition===cond);
    verifyBar(b,display(r,k),'ID '+c);stressBars++;
   }
   widths();
  }
 }
}
for(const id of wk){
 $('stress').querySelector('[data-primary="'+id+'"]').click();
 check(+$('id').value===id&&$('mode').value==='Fused','stress to explorer');
}
check(cellsSeen===2688&&genBars===224&&stressBars===216,'coverage');

for(const d of document.querySelectorAll('details:not([hidden])'))d.open=true;
widths();
check(!document.body.innerText.match(/\b(NaN|undefined|Infinity)\b/),'invalid display value');
document.documentElement.setAttribute('data-verified','yes');
})();
</script>"""

def run():
    chrome=os.environ.get("CHROME_BIN") or shutil.which("google-chrome") or shutil.which("chromium")
    if not chrome:raise RuntimeError('Set CHROME_BIN to a Chromium-compatible browser')
    page=Path(__file__).with_name('VERIBIOTA-062.html').read_text(encoding='utf8')
    args=['--disable-gpu','--disable-background-networking','--no-first-run']
    with tempfile.TemporaryDirectory() as d:
        f=Path(d)/'test.html'
        f.write_text(page.replace('</html>',test+'</html>'),encoding='utf8')
        for width in (390,1380):
            if '--playwright' in sys.argv:
                from playwright.sync_api import sync_playwright
                with sync_playwright() as p:
                    b=p.chromium.launch(executable_path=chrome,args=args)
                    tab=b.new_page(offline=True,viewport={'width':width,'height':960})
                    errors=[]
                    tab.on('pageerror',lambda e:errors.append(str(e)))
                    tab.goto(f.resolve().as_uri(),timeout=75000)
                    assert not errors and tab.locator('html').get_attribute('data-verified')=='yes',errors
                    b.close()
            else:
                command=[chrome,'--headless','--no-sandbox',*args,'--user-data-dir='+d+'/profile'+str(width),
                         '--window-size='+str(width)+',960','--dump-dom',f.resolve().as_uri()]
                r=subprocess.run(command,capture_output=True,timeout=75)
                assert r.returncode==0 and b'data-verified="yes"' in r.stdout[:2000],(r.stdout[:200],r.stderr[-1400:])
            print('Browser passed at width',width,'including 2,688 grid values, 1,176 paired comparisons, 672 job sensitivity rows, 12 CPU bars, 224 generalization bars and 216 stress bars.')

if __name__=='__main__':
    if not __debug__:raise RuntimeError("Enable assertions")
    run()
