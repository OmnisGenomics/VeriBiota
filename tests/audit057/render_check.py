"""Optional browser checks for the rendered offline dashboard."""
from pathlib import Path
import shutil,subprocess,tempfile
chrome=shutil.which("google-chrome") or shutil.which("chromium")
assert chrome
test="""<script>
let check=v=>{if(!v)throw Error('Dashboard assertion failed')};
check($('score').rows.length===4&&$('failed').rows.length===2);
for(let s of ['','A','B'])for(let c of ['all',0,9,14,15,22,23,24,25])for(let env of ['Hosted','Fixed']){
 $('suite').value=s;$('work').value=c;$('env').value=env;
 for(let k of ['late','producer_late','late_both','median','p95']){
  $('metric').value=k;probe();check(document.querySelectorAll('.bar strong').length===8);
  check($('stage').rows.length===4&&$('refs').rows.length===4&&$('jobs').rows.length===(s?10:20));
 }
}
for(let m of ['Both','Early','Ready','Wide','Spin','Immediate','Duplicate'])for(let k of ['p95','median']){
 $('mode').value=m;$('measure').value=k;draw();
 let buttons=[...document.querySelectorAll('[data-i]')];check(buttons.length===112);
 check($('details').rows.length===4);buttons[0].click();check($('id').value==='0');
}
document.documentElement.setAttribute('data-verified','yes');
</script>"""
page=Path('VERIBIOTA-057.html').read_text()
with tempfile.TemporaryDirectory() as d:
    f=Path(d)/'test.html'
    f.write_text(page.replace('</html>',test+'</html>'))
    for width in (390,1380):
        r=subprocess.run([chrome,'--headless','--no-sandbox','--disable-gpu','--disable-background-networking','--no-first-run','--user-data-dir='+d+'/profile','--window-size='+str(width)+',960','--dump-dom',f.as_uri()],capture_output=True,timeout=75)
        assert b'data-verified="yes"' in r.stdout[:2000],(r.stdout[:200],r.stderr[-400:])
        print('Browser check passed at width',width)
