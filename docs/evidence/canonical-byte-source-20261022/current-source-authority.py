"""Finite source-role inventory from the unchanged registration parser; no Rust execution."""
from pathlib import Path
import argparse,json,re,hashlib,tomllib
from functools import lru_cache
A=argparse.ArgumentParser();A.add_argument('--repo',type=Path,required=True);A.add_argument('--out',type=Path);a=A.parse_args();R=a.repo.resolve();D=R/'docs/evidence/production-source-authority-partition-20261016';O=a.out or Path(__file__).resolve().parent;O.mkdir(parents=True,exist_ok=True)
sha=lambda b:hashlib.sha256(b).hexdigest();ns={};parser=D/'original-module-parser-prefix.py';exec(compile(parser.read_text(),str(parser),'exec'),ns);ns['R']=R;ns['mask']=lru_cache(maxsize=16)(ns['mask']);original=ns['parse'];files={}
def capture(p,prefix,chain,kind,package,custom_path=False):
 p=p.resolve()
 if p.is_file():files.setdefault(str(p.relative_to(R)),[]).append((kind,chain,package,None))
 return original(p,prefix,chain,kind,package,custom_path)
ns['parse']=capture
for p,k in [('src/lib.rs','lib'),('tests/hir_module_boundaries.rs','test:hir_module_boundaries'),('tests/workspace.rs','test:workspace'),('tests/wasm.rs','test:wasm')]:capture(R/p,[],[],k,'semaprax')
# These are registration witnesses only; every production forbidden predicate remains unchanged.
for p,k in [('src/main.rs','bin:semaprax'),('tests/cli_help_surface_v1.rs','test:cli_help_surface_v1'),('tests/project.rs','test:project')]:capture(R/p,[],[],k,'semaprax')
capture(R/'crates/semaprax-toolchain/tests/cli_help_surface_v1.rs',[],[],'test:cli_help_surface_v1','semaprax-toolchain')
mask=ns['mask']
def closed(kind,chain):return kind.startswith('test:') or any(any(re.fullmatch(r'#\[\s*cfg\s*\(\s*test\s*\)\s*\]',x) for x in n['attributes']) for n in chain)
def close(m,i,left,right):
 depth=1;j=i+1
 while depth:
  depth+=(m[j]==left)-(m[j]==right);j+=1
 return j
# Expand only the existing literal inventory macro language, never Rust bodies.
# Normalize only the exact declared test-transport macro for the unchanged
# literal-inventory grammar. The current raw source bytes are never normalized.
JOIN='macro_rules! audit_source_join { ($($piece:expr),* $(,)?) => {{ let pieces: &[&str] = &[$(&$piece),*]; pieces.concat() }}; }'
def inventory_transport(s):
 assert s.count(JOIN)==1
 return s.replace(JOIN,'',1).replace('audit_source_join!', 'concat!')
def inventory_macros(inv):
 im=mask(inv);macros={}
 for t in re.finditer(r'macro_rules!\s+(\w+)\s*\{',im):
  end=close(im,t.end()-1,'{','}');body=inv[t.end():end-1];bm=mask(body);arms={}
  for v in re.finditer(r'\(([^)]*)\)\s*=>\s*\{',bm):
   arms[v[1].strip()]=body[v.end():close(bm,v.end()-1,'{','}')-1]
  macros[t[1]]=arms
 return macros
inv=inventory_transport((R/'tests/workspace/semantic_graph/source_inventory.rs').read_text())
hir=inventory_transport((R/'tests/hir_module_boundaries.rs').read_text())
macros=inventory_macros(inv)
for name,arms in inventory_macros(hir).items():
 assert name not in macros,('ambiguous inventory macro',name)
 macros[name]=arms
table_paths={}
for argument,body in macros['current_table_file'].items():
 key=re.fullmatch(r'(p[0-9]+) \$tail:literal',argument)[1]
 pieces=re.fullmatch(r'\s*include_str!\(concat!\(("(?:[^"\\]|\\.)*"), ("(?:[^"\\]|\\.)*"), \$tail\)\)\s*',body)
 assert pieces,key
 table_paths[key]=json.loads(pieces[1])+json.loads(pieces[2])
class Expr:
 def __init__(self,s,base):self.s=s;self.i=0;self.base=base
 def skip(self):
  while True:
   while self.i<len(self.s) and self.s[self.i].isspace():self.i+=1
   if self.s.startswith('//',self.i):self.i=self.s.find('\n',self.i);continue
   if self.s.startswith('/*',self.i):self.i=self.s.index('*/',self.i)+2;continue
   break
 def eat(self,t):self.skip();assert self.s.startswith(t,self.i),(t,self.s[self.i:self.i+70]);self.i+=len(t)
 def string(self):
  self.skip();m=re.match(r'"(?:\\.|[^"\\])*"',self.s[self.i:]);assert m;self.i+=len(m[0]);return json.loads(m[0])
 def expr(self):
  self.skip()
  if self.s[self.i]=='"':return [{'literal':self.string()}]
  m=re.match(r'(\w+)\s*!\s*\(',self.s[self.i:]);assert m,self.s[self.i:self.i+100];self.i+=len(m[0]);n=m[1]
  if n=='include_str':
   self.skip()
   if self.s.startswith('concat!',self.i):
    chunks=self.expr();assert all('literal'in chunk for chunk in chunks)
    path=''.join(chunk['literal'] for chunk in chunks)
   else:path=self.string()
   self.eat(')');return [{'path':str((self.base/path).resolve().relative_to(R))}]
  if n in ('current_table_file','current_table_rows'):
   result=[]
   while True:
    self.skip();token=re.match(r'p[0-9]+',self.s[self.i:]);assert token
    self.i+=len(token[0]);prefix=table_paths[token[0]];path=prefix+self.string()
    result.append({'path':str((self.base/path).resolve().relative_to(R))})
    self.skip()
    if self.s[self.i]==')':self.i+=1;return result
    assert n=='current_table_rows'
    self.eat(',')
  if n=='concat':
   out=[]
   while True:
    self.skip()
    if self.s[self.i]==')':self.i+=1;return out
    out+=self.expr();self.skip()
    if self.s[self.i]==',':self.i+=1
  assert n in macros,n;end=self.s.index(')',self.i);key=self.s[self.i:end].strip();self.i=end+1;return Expr(macros[n][key],self.base).expr()
at=hir.index('concat!(',hir.index('let validation_raw'));hir_chunks=Expr(hir[at:],R/'tests').expr()
projection_parts=[('semantic_graph_private_layout_owned_source_inventory',''),('semantic_graph_projection_child_source_inventory','type_rewrite'),('semantic_graph_projection_child_source_inventory','import_stub'),('semantic_graph_projection_child_source_inventory','uncached_peak'),('semantic_graph_projection_root_source_inventory','')]+[('semantic_graph_projection_child_source_inventory',x) for x in ['local_identity','call_identity','call_sites','cost','declaration_cost','identity_slots','statement_segment','defaults']]
projection_chunks=[]
for i,(n,k) in enumerate(projection_parts):
 if i:projection_chunks.append({'literal':'\n'})
 projection_chunks+=Expr(macros[n][k],R/'tests/workspace').expr()
needed={x['path'] for x in hir_chunks+projection_chunks if 'path'in x}
# The existing parser's include! / test-data edges are authenticated literally.
def compiled_acquisition_prefix(record):
 value=record[3]
 if value is None:return []
 edges=value if isinstance(value,list)else [value]
 return edges if all(edge['text'].lstrip().startswith('include!')for edge in edges)else None
def literal_inventory_acquisitions(needed, registered):
    # Keep parent and occurrence order while indexing literal include edges.
    by_target = {target: [] for target in needed}
    names = {Path(target).name for target in needed}
    for parent, registrations in registered:
        if not all(closed(record[0], record[1]) for record in registrations):
            continue
        text = (R / parent).read_text()
        if 'include!(' not in text and 'include_str!(' not in text:
            continue
        if not any(name in text for name in names):
            continue
        masked = mask(text)
        for match in re.finditer(r'\binclude(?:_str)?!\(\s*"([^"]+)"\s*\)', text):
            if not masked.startswith('include', match.start()):
                continue
            target = str(((R / parent).parent / match[1]).resolve().relative_to(R))
            if target not in by_target:
                continue
            edge = {'parent': parent, 'start': len(text[:match.start()].encode()),
                    'text': match[0], 'attributes': [], 'child': target}
            rows = by_target[target]
            for record in registrations:
                prefix = compiled_acquisition_prefix(record)
                if prefix is None:
                    continue
                folded = (*record[:3], edge)
                if (not prefix or record[1]) and folded not in rows:
                    rows.append(folded)
                if prefix:
                    expanded = (*record[:3], prefix + [edge])
                    if expanded not in rows:
                        rows.append(expanded)
    return by_target

registered=[(parent,tuple(registrations))for parent,registrations in files.items()]
acquisitions=literal_inventory_acquisitions(needed,registered)
for target in sorted(needed):
 candidates=acquisitions[target]
 assert candidates or target in files,('unclassified inventory source',target)
 records=files.setdefault(target,[])
 for candidate in candidates:
  if candidate not in records:records.append(candidate)
# Two historical source-as-text inventories expand these literal fragments.
# Their folded v1 traces remain compatibility DATA, never compilation evidence.
DATA_PROJECTIONS=frozenset([
 ('src/source_reflows_merge/main67107_inputs_tail.rs','tests/workspace/semantic_graph/source_inventory.rs'),
 ('crates/semaprax-native-rust-interop-builder/src/implementation/tests/ledger_capacity/source_inventory.rs','crates/semaprax-native-rust-interop-builder/src/implementation/tests/ledger_capacity/source_inventory_leaf_views.rs'),
 ('tests/workspace/semantic_graph.rs','tests/workspace/semantic_graph/source_inventory.rs'),
])
def projection_fragment_edge(parent,target):
 assert (parent,target) in DATA_PROJECTIONS
 text=(R/parent).read_text();masked=mask(text);matches=[]
 for use in re.finditer(r'\binclude!\s*\(',masked):
  match=re.match(r'include!\s*\(\s*"([^"]+)"\s*\)',text[use.start():])
  # Other tokens in this read-only text are not interpreted or executed.
  if match is None:continue
  if ((R/parent).parent/match[1]).resolve()!=(R/target).resolve():continue
  matches.append({'parent':parent,'start':len(text[:use.start()].encode()),
                  'text':match[0],'attributes':[],'child':target})
 assert len(matches)==1,'text projection requires one exact literal fragment'
 return matches[0]
def data_projection_records(parent,target,edge,records):
 if (parent,target) not in DATA_PROJECTIONS:return []
 result=[]
 for record in records:
  acquisition=record[3]
  edges=acquisition if isinstance(acquisition,list)else [acquisition]
  data=edges[-1]
  if data is None or not data['text'].lstrip().startswith('include_str!'):continue
  assert closed(record[0],record[1]),'data projection cannot supply production authority'
  assert data['child']==parent
  # Reproduce the sealed v1 text projection, retaining the complete actual
  # acquisition separately rather than calling the projection a compilation.
  result.append(((record[0],record[1],record[2],edge),
                 {'parent':parent,'fragment':target,'kind':record[0],
                  'package':record[2],'module_chain':record[1],
                  'data_acquisition':data,'data_path':edges,'text_fragment':edge,
                  'authority':'none; closed read-only text projection'}))
 return result
def projection_fragment_edges(parent,target):
 if parent!='src/source_reflows_merge/main67107_inputs_tail.rs':
  return [projection_fragment_edge(parent,target)]
 assert (parent,target) in DATA_PROJECTIONS
 text=(R/parent).read_text();masked=mask(text);edges=[]
 for match in re.finditer(r'\binclude_str!\(\s*"([^"]+)"\s*\)',text):
  if not masked.startswith('include_str',match.start()):continue
  if ((R/parent).parent/match[1]).resolve()!=(R/target).resolve():continue
  edges.append({'parent':parent,'start':len(text[:match.start()].encode()),
                'text':match[0],'attributes':[],'child':target})
 assert len(edges)==2,'legacy tail requires both exact literal data readers'
 return edges
roots={('semaprax','lib'):'src/lib.rs',('semaprax','bin:semaprax'):'src/main.rs',('semaprax','test:hir_module_boundaries'):'tests/hir_module_boundaries.rs',('semaprax','test:workspace'):'tests/workspace.rs',('semaprax','test:wasm'):'tests/wasm.rs',('semaprax','test:project'):'tests/project.rs',('semaprax','test:cli_help_surface_v1'):'tests/cli_help_surface_v1.rs',('semaprax-toolchain','test:cli_help_surface_v1'):'crates/semaprax-toolchain/tests/cli_help_surface_v1.rs'}
def registration_key(node):
 return node['source_path'],node['line'],node['module'],tuple(node['attributes'])

def registration_spans(paths, files, compatibility):
 """Read each registered parent once and retain only its declaration spans."""
 required={}
 for path in paths:
  for record in files[path]+compatibility.get(path,[]):
   for node in record[1]:
    parent,line,module,attributes=registration_key(node)
    required.setdefault(parent,set()).add((line,module,attributes))

 spans={}
 for parent,nodes in required.items():
  text=(R/parent).read_text()
  masked=mask(text)
  line_starts=[0]
  for line_text in text.splitlines(keepends=True):
   line_starts.append(line_starts[-1]+len(line_text))
  ascii_text=text.isascii()
  for line,module,attributes in nodes:
   line_start=line_starts[min(line-1,len(line_starts)-1)]
   pattern=re.compile(r'(?:pub(?:\([^)]*\))?\s+)?mod\s+'+re.escape(module)+r'\s*[;{]')
   match=pattern.search(masked,line_start)
   assert match
   start=match.start()
   for attribute in reversed(attributes):
    start=text.rfind(attribute,0,start)
    assert start>=0
   byte_start=start if ascii_text else len(text[:start].encode())
   spans[parent,line,module,attributes]=(byte_start,text[start:match.end()])
 return spans

def manifest(chunks):
 raw_paths={x['path']for x in chunks if 'path'in x}
 # Follow the actual registered module closure, including every production
 # descendant and closed test child absent from the older textual union.
 paths=set(raw_paths)
 for path,records in files.items():
  if any(any(node['source_path']in raw_paths for node in record[1])for record in records):paths.add(path)
 compiled_scan=set(paths)
 # Every actual module-chain parent is itself classified, not only hashed.
 # Membership follows these real edges and must never meet an unclassified
 # parent that an expanded data bridge happens to make visible.
 while True:
  parents={node['source_path']for path in paths for record in files[path]for node in record[1]}
  missing=parents-paths
  if not missing:break
  assert missing<=set(files),'module-chain parent lacks actual registration'
  paths.update(missing)
 # Literal compiled include! fragments are children too. Unknown/nonliteral
 # include forms fail this finite inventory rather than narrowing the scan.
 # Classifying an acquisition ancestor does not interpret its arbitrary
 # macro bodies as fresh compiled inventory roots.
 pending=list(compiled_scan);walked=set()
 while pending:
  parent=pending.pop()
  if parent in walked:continue
  walked.add(parent);text=(R/parent).read_text()
  if 'include!' not in text:continue
  masked=mask(text)
  for use in re.finditer(r'\binclude!\s*\(',masked):
   match=re.match(r'include!\s*\(\s*"([^"]+)"\s*\)',text[use.start():]);assert match,('nonliteral compiled include requires explicit inventory',parent)
   target=str(((R/parent).parent/match[1]).resolve().relative_to(R))
   if target not in paths:paths.add(target);pending.append(target)
   parents=[record for record in files[parent]if compiled_acquisition_prefix(record) is not None]
   # A file acquired only as test DATA does not execute its include tokens.
   # New nested compiled fragments still require an explicit registration.
   assert parents or target in files,'nested include requires explicit inherited registration'
   edge={'parent':parent,'start':len(text[:use.start()].encode()),'text':match[0],'attributes':[],'child':target}
   # A prior literal test-data acquisition cannot hide a compiled production
   # include of the same whole file. Retain every existing acquisition chain.
   records=files.setdefault(target,[])
   for record in parents:
    prefix=compiled_acquisition_prefix(record)
    inherited=(record[0],record[1],record[2],prefix+[edge]if prefix else edge)
    if inherited not in records:records.append(inherited)
 # Compiled fragments were not necessarily raw roots. Acquire their direct
 # closed data channels too, retaining every existing record and its order.
 acquisition_targets=paths|{parent for parent,target in DATA_PROJECTIONS if target in paths}
 registered_current=[(parent,tuple(records))for parent,records in files.items()]
 acquired=literal_inventory_acquisitions(acquisition_targets,registered_current)
 for target in sorted(acquisition_targets):
  for record in acquired[target]:
   rows=files.setdefault(target,[])
   if record not in rows:rows.append(record)
 compatibility={};projection_bindings=[]
 for parent,target in sorted(DATA_PROJECTIONS):
  if parent not in files or target not in paths:continue
  for edge in projection_fragment_edges(parent,target):
   for record,witness in data_projection_records(parent,target,edge,files[parent]):
    assert all(closed(r[0],r[1])for r in files[target]),'compatibility target must remain test-only'
    rows=compatibility.setdefault(target,[])
    if (record[1] or roots[(record[2],record[0])]==edge['parent']) and record not in rows:rows.append(record)
    projection_bindings.append(witness)
    # Preserve the complete explicit data bridge as well as its historical
    # folded projection. Both are closed text witnesses, never compilation.
    expanded=(record[0],record[1],record[2],witness['data_path']+[edge])
    if expanded not in rows:rows.append(expanded)
 closure=sorted(paths-raw_paths);classes={};source_paths=set(paths)
 spans=registration_spans(paths,files,compatibility)
 for p in sorted(paths):
  chains=[]
  for record in files[p]+compatibility.get(p,[]):
   kind,chain=record[:2];edges=[]
   for i,node in enumerate(chain):
    parent=node['source_path'];start,text=spans[registration_key(node)]
    acquisition=record[3][0]if isinstance(record[3],list)else record[3]
    child=chain[i+1]['source_path']if i+1<len(chain)else (acquisition['parent']if acquisition is not None else p)
    edges.append({'parent':parent,'start':start,'text':text,'attributes':node['attributes'],'child':child});source_paths.update([parent,child])
   for edge in (record[3]if isinstance(record[3],list)else [record[3]])if record[3]is not None else []:
    edges.append(edge);source_paths.update([edge['parent'],edge['child']])
   root=roots[(record[2],kind)];value={'root':root,'kind':'lib'if kind=='lib'else 'bin' if kind.startswith('bin:') else 'test','package':record[2],'edges':edges};source_paths.add(root)
   if value not in chains:chains.append(value)
  is_test=all(closed(record[0],record[1])for record in files[p]);classes[p]={'role':'test-only'if is_test else'production','chains':chains}
 source_paths.add('Cargo.toml');sources={}
 for p in sorted(source_paths):
  raw=(R/p).read_bytes()
  sources[p]={'length':len(raw),'sha256':sha(raw)}
 (O/('text-projection-'+sha(json.dumps(chunks,sort_keys=True).encode())[:12]+'.json')).write_text(json.dumps({'mode':'READ_ONLY_TEXT_COMPATIBILITY_NOT_COMPILATION','projections':projection_bindings},indent=2)+'\n')
 return {'schema':'semaprax.source-authority-partition.v1','parser_sha256':sha(parser.read_bytes()),'sources':sources,'classes':classes,'chunks':chunks,'closure_only':closure}
for name,chunks in [('hir',hir_chunks),('projection',projection_chunks)]:
 result=manifest(chunks);(O/(name+'.json')).write_text(json.dumps(result,separators=(',',':'))+'\n');print(name,'chunks',len(chunks),'production',sum(x['role']=='production'for x in result['classes'].values()),'testonly',sum(x['role']=='test-only'for x in result['classes'].values()),'bytes',(O/(name+'.json')).stat().st_size)
