V10_SCHEMA = 'semaprax.finite-source-overlay-page.v10'
V10_PREFIX_LIMIT = 32
def v10_archive_slots(page, transform):
 result=copy.deepcopy(page)
 def pin_slot(value,named):
  if type(value) is not list:return
  count=3 if named else 2
  if len(value)==count+1:value[count]=transform(value[count])
 def row_slots(row):
  assert type(row) is dict, 'v10 literal row'
  if 'current' in row:pin_slot(row['current'],False)
  if 'views' in row:
   assert type(row['views']) is list, 'v10 views'
   for view in row['views']:pin_slot(view,True)
 def fragment_slots(fragments):
  if fragments is None:return
  assert type(fragments) is list, 'v10 fragments'
  for fragment in fragments:
   assert type(fragment) is dict, 'v10 fragment row'
   if 'canonical_source' not in fragment:row_slots(fragment)
 for group in ('replacements','additions'):
  assert type(result[group]) is list, 'v10 rows'
  for row in result[group]:
   assert type(row) is dict, 'v10 row'
   if 'old519_index' in row:
    assert group=='replacements' and keys(row,('old519_index',)), 'v10 indexed row'
    reference=row['old519_index']
    assert type(reference) is list and len(reference)==4, 'v10 old519 arity'
    pin_slot(reference[1],False)
    assert type(reference[2]) is list, 'v10 appended views'
    for view in reference[2]:pin_slot(view,True)
    fragment_slots(reference[3])
   else:
    row_slots(row)
    if 'fragments' in row:fragment_slots(row['fragments'])
 return result

def v10_prefix_table(page):
 prefixes=page.get('archive_prefixes')
 assert type(prefixes) is list and 0<len(prefixes)<=V10_PREFIX_LIMIT, 'v10 archive prefix count'
 assert all(type(prefix) is str and prefix.endswith('/') and normal(prefix[:-1]) for prefix in prefixes), 'v10 archive prefix directory'
 assert len(set(prefixes))==len(prefixes), 'v10 archive prefix directory'
 return prefixes

def expand_v10_archive_prefixes(page):
 assert page['schema']==V10_SCHEMA, 'v10 schema'
 prefixes=v10_prefix_table(page);uses=[0]*len(prefixes)
 def expand(value):
  if type(value) is str:
   assert not any(value.startswith(prefix) for prefix in prefixes), 'v10 uninterned archive'
   return value
  assert type(value) is list and len(value)==2, 'v10 archive reference'
  index,suffix=value
  assert type(index) is int and 0<=index<len(prefixes), 'v10 archive prefix index'
  assert type(suffix) is str, 'v10 archive suffix type'
  path=prefixes[index]+suffix
  assert normal(path), 'v10 expanded archive path'
  longest=max((len(prefix),position) for position,prefix in enumerate(prefixes) if path.startswith(prefix))[1]
  assert longest==index, 'v10 noncanonical archive prefix'
  uses[index]+=1
  return path
 result=v10_archive_slots(page,expand)
 assert all(count>=2 for count in uses), 'v10 unused archive prefix'
 del result['archive_prefixes'];result['schema']=V9_SCHEMA
 return result

def v10_candidate_prefixes(page):
 counts={}
 def collect(value):
  if type(value) is not str:return value
  parts=value.split('/')
  for end in range(1,len(parts)):
   prefix='/'.join(parts[:end])+'/'
   if normal(prefix[:-1]):counts[prefix]=counts.get(prefix,0)+1
  return value
 v10_archive_slots(page,collect)
 return sorted(prefix for prefix,count in counts.items() if count>=2)

def encode_v10_with_prefixes(page,prefixes):
 uses=[0]*len(prefixes)
 def encode(value):
  assert type(value) is str, 'v10 V9 archive type'
  choices=[(len(prefix),position,prefix) for position,prefix in enumerate(prefixes) if value.startswith(prefix)]
  if not choices:return value
  _,position,prefix=max(choices);uses[position]+=1
  return [position,value[len(prefix):]]
 result=v10_archive_slots(page,encode)
 assert all(count>=2 for count in uses), 'v10 unused archive prefix'
 result['schema']=V10_SCHEMA;result['archive_prefixes']=list(prefixes)
 return result

def encode_v10_archive_prefixes(page,page_cap=PAGE_CAP,headroom=0):
 assert page['schema']==V9_SCHEMA, 'v10 input schema'
 candidates=v10_candidate_prefixes(page);selected=[];size=len(canonical(page))
 while len(selected)<V10_PREFIX_LIMIT:
  choices=[]
  for prefix in candidates:
   if prefix in selected:continue
   trial=selected+[prefix]
   try:encoded=encode_v10_with_prefixes(page,trial)
   except AssertionError:continue
   choices.append((len(canonical(encoded)),prefix,encoded))
  assert choices, 'v10 no useful archive prefixes'
  next_size,prefix,encoded=min(choices,key=lambda row:row[:2])
  assert next_size<size, 'v10 archive prefixes do not reduce page'
  selected.append(prefix);size=next_size
  if size<=page_cap-headroom:break
 assert size<=page_cap-headroom, 'v10 fixed page cap'
 restored=expand_v10_archive_prefixes(encoded)
 assert canonical(restored)==canonical(page), 'v10 ENTIRE V9 page inverse'
 return encoded

V11_SCHEMA = 'semaprax.finite-source-overlay-page.v11'
def v11_digest(value, encode=False):
 assert type(value) is str, 'v11 digest type'
 if encode:
  assert len(value)==64 and all(c in '0123456789abcdef' for c in value), 'v11 hex digest'
  return base64.urlsafe_b64encode(bytes.fromhex(value)).decode('ascii').rstrip('=')
 assert len(value)==43 and all(c in 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_' for c in value), 'v11 digest alphabet or length'
 raw=base64.b64decode(value+'=',altchars=b'-_',validate=True)
 assert len(raw)==32 and base64.urlsafe_b64encode(raw).decode('ascii').rstrip('=')==value, 'v11 canonical digest'
 return raw.hex()

def transform_v11_digest_slots(page, encode=False):
 # Only positional V9 pin digests, one row/fragment level. Object pins,
 # unknown metadata, archive references and source/view names stay literal.
 result=copy.deepcopy(page)
 def pin_slot(value,named):
  if type(value) is not list:return
  count=3 if named else 2;offset=1 if named else 0
  assert len(value) in (count,count+1), 'v11 pin arity'
  if named:assert type(value[0]) is str, 'v11 view name'
  assert type(value[offset]) is int and 0<=value[offset]<=SOURCE_CAP, 'v11 length'
  value[offset+1]=v11_digest(value[offset+1],encode)
 def views(value):
  assert type(value) is list, 'v11 views'
  for view in value:pin_slot(view,True)
 def row(value):
  assert type(value) is dict, 'v11 literal row'
  if 'current' in value:pin_slot(value['current'],False)
  if 'views' in value:views(value['views'])
 def fragments(value):
  if value is None:return
  assert type(value) is list, 'v11 fragments'
  for fragment in value:
   assert type(fragment) is dict, 'v11 fragment row'
   if 'canonical_source' not in fragment:row(fragment)
 for group in ('replacements','additions'):
  assert type(result[group]) is list, 'v11 rows'
  for value in result[group]:
   assert type(value) is dict, 'v11 row'
   if 'old519_index' in value:
    assert group=='replacements' and keys(value,('old519_index',)), 'v11 indexed row'
    reference=value['old519_index']
    assert type(reference) is list and len(reference)==4, 'v11 old519 arity'
    pin_slot(reference[1],False);views(reference[2]);fragments(reference[3])
   else:
    row(value)
    if 'fragments' in value:fragments(value['fragments'])
 return result

def expand_v11_digest_pins(page):
 assert page['schema']==V11_SCHEMA, 'v11 schema'
 result=transform_v11_digest_slots(page);result['schema']=V10_SCHEMA
 return result

def encode_v11_digest_pins(page):
 assert page['schema']==V10_SCHEMA, 'v11 input schema'
 result=transform_v11_digest_slots(page,True);result['schema']=V11_SCHEMA
 assert canonical(expand_v11_digest_pins(result))==canonical(page), 'v11 ENTIRE V10 page inverse'
 assert len(canonical(result))<=PAGE_CAP, 'v11 same one-page cap'
 return result

V12_SCHEMA = 'semaprax.finite-source-overlay-page.v12'
V12_KEYS = ('schema','index','total_pages','predecessor','replacements','additions','archive_prefixes')
def v12_view_slots(page, convert):
 # Exactly V11's named positional pin slots; no recursive metadata rewrite.
 def views(value):
  assert type(value) is list, 'v12 views'
  for view in value:
   if type(view) is dict:continue
   assert type(view) is list and len(view) in (3,4), 'v12 named pin arity'
   view[0]=convert(view[0])
 def row(value):
  assert type(value) is dict, 'v12 literal row'
  if 'views' in value:views(value['views'])
 def fragments(value):
  if value is None:return
  assert type(value) is list, 'v12 fragments'
  for fragment in value:
   assert type(fragment) is dict, 'v12 fragment row'
   if 'canonical_source' not in fragment:row(fragment)
 for group in ('replacements','additions'):
  assert type(page[group]) is list, 'v12 rows'
  for value in page[group]:
   assert type(value) is dict, 'v12 row'
   if 'old519_index' in value:
    assert group=='replacements' and keys(value,('old519_index',)), 'v12 indexed row'
    ref=value['old519_index']
    assert type(ref) is list and len(ref)==4, 'v12 old519 arity'
    views(ref[2]);fragments(ref[3])
   else:
    row(value)
    if 'fragments' in value:fragments(value['fragments'])

def expand_v12_view_labels(page):
 assert keys(page,(*V12_KEYS,'view_labels')) and page['schema']==V12_SCHEMA, 'v12 envelope'
 assert len(canonical(page))<=PAGE_CAP, 'v12 same one-page cap'
 declarations=page['view_labels']
 assert type(declarations) is list, 'v12 dictionary'
 labels=[];unique=set()
 for index,declaration in enumerate(declarations):
  assert type(declaration) is list and len(declaration)==2, 'v12 declaration arity'
  assert type(declaration[0]) is int and declaration[0]==index, 'v12 duplicate or noncontiguous index'
  label=declaration[1]
  assert type(label) is str and label not in unique, 'v12 duplicate or nonstring label'
  unique.add(label);labels.append(label)
 seen=set();expanded=0
 def validate(index):
  nonlocal expanded
  assert type(index) is int and 0<=index<len(labels), 'v12 unknown label index'
  if index not in seen:
   assert index==len(seen), 'v12 noncanonical first-use order'
   seen.add(index)
  expanded+=len(canonical(labels[index]))-1
  assert expanded<=SOURCE_CAP, 'v12 expanded label bound'
  return index
 # First pass bounds expansion without publishing even one expanded label.
 result=copy.deepcopy(page);v12_view_slots(result,validate)
 assert len(seen)==len(labels), 'v12 unreferenced declaration'
 v12_view_slots(result,lambda index:labels[index])
 del result['view_labels'];result['schema']=V11_SCHEMA
 return result

def encode_v12_view_labels(page, transport_cap=PAGE_CAP):
 assert keys(page,V12_KEYS) and page['schema']==V11_SCHEMA, 'v12 input envelope'
 result=copy.deepcopy(page);labels=[];indices={}
 def encode(label):
  assert type(label) is str, 'v12 V11 named label'
  if label not in indices:indices[label]=len(labels);labels.append(label)
  return indices[label]
 v12_view_slots(result,encode)
 result['schema']=V12_SCHEMA;result['view_labels']=[[i,label]for i,label in enumerate(labels)]
 assert len(canonical(result))<=transport_cap, 'v12 same one-page cap'
 decoder=expand_v12_view_labels if transport_cap==PAGE_CAP else _expand_v12_logical_view_labels
 assert canonical(decoder(result))==canonical(page), 'v12 ENTIRE V11 page inverse'
 return result

# V13 transports only repeated digests in V12's known positional pin slots.
V13_SCHEMA = 'semaprax.finite-source-overlay-page.v13'
def v13_digest_slots(page, convert):
 def pin(value,named):
  if type(value) is dict:return
  offset=int(named)
  assert type(value) is list and len(value) in (offset+2,offset+3), 'v13 pin arity'
  assert type(value[offset]) is int and 0<=value[offset]<=SOURCE_CAP, 'v13 pin length'
  value[offset+1]=convert(value[offset+1])
 def row(value):
  assert type(value) is dict, 'v13 literal row'
  if 'current' in value:pin(value['current'],False)
  if 'views' in value:
   assert type(value['views']) is list, 'v13 views'
   for view in value['views']:pin(view,True)
 def fragments(value):
  if value is None:return
  assert type(value) is list, 'v13 fragments'
  for fragment in value:
   assert type(fragment) is dict, 'v13 fragment row'
   if 'canonical_source' not in fragment:row(fragment)
 for group in ('replacements','additions'):
  assert type(page[group]) is list, 'v13 rows'
  for value in page[group]:
   assert type(value) is dict, 'v13 row'
   if 'old519_index' in value:
    assert group=='replacements' and keys(value,('old519_index',)), 'v13 indexed row'
    ref=value['old519_index']
    assert type(ref) is list and len(ref)==4, 'v13 old519 arity'
    pin(ref[1],False)
    assert type(ref[2]) is list, 'v13 views'
    for view in ref[2]:pin(view,True)
    fragments(ref[3])
   else:
    row(value)
    if 'fragments' in value:fragments(value['fragments'])

def expand_v13_digest_table(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table')) and page['schema']==V13_SCHEMA, 'v13 envelope'
 assert len(canonical(page))<=PAGE_CAP, 'v13 same one-page cap'
 declarations=page['digest_table']
 assert type(declarations) is list, 'v13 dictionary'
 unique=set()
 for value in declarations:
  v11_digest(value)
  assert value not in unique, 'v13 duplicate declaration'
  unique.add(value)
 result=copy.deepcopy(page);del result['digest_table'];result['schema']=V12_SCHEMA
 expanded=len(canonical(result));uses=[0]*len(declarations);next_index=0;literals=set()
 def index(value):
  assert type(value) is int and 0<=value<len(declarations), 'v13 unknown digest index'
  return value
 def validate(value):
  nonlocal expanded,next_index
  if type(value) is str:
   v11_digest(value)
   assert value not in unique and value not in literals, 'v13 uninterned or aliased digest'
   literals.add(value)
  else:
   position=index(value)
   if uses[position]==0:
    assert position==next_index, 'v13 noncanonical first-use order'
    next_index+=1
   uses[position]+=1;expanded+=46-len(canonical(value))
  assert expanded<=SOURCE_CAP, 'v13 expanded bound'
  return value
 v13_digest_slots(result,validate)
 assert all(count>=2 for count in uses), 'v13 declaration requires repeated use'
 v13_digest_slots(result,lambda value:value if type(value)is str else declarations[index(value)])
 assert len(canonical(result))==expanded and expanded<=SOURCE_CAP, 'v13 expanded bound'
 return result

def encode_v13_digest_table(page):
 assert keys(page,(*V12_KEYS,'view_labels')) and page['schema']==V12_SCHEMA, 'v13 input envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v13 logical input bound'
 result=copy.deepcopy(page);counts={}
 def count(value):
  v11_digest(value);counts[value]=counts.get(value,0)+1
  return value
 v13_digest_slots(result,count)
 indices={};table=[]
 def encode(value):
  if counts[value]<2:return value
  if value not in indices:indices[value]=len(table);table.append(value)
  return indices[value]
 v13_digest_slots(result,encode)
 result['schema']=V13_SCHEMA;result['digest_table']=table
 assert len(canonical(result))<=PAGE_CAP, 'v13 same one-page cap'
 assert canonical(expand_v13_digest_table(result))==canonical(page), 'v13 ENTIRE V12 page inverse'
 return result

# Internal V13-only logical frontier; public V12 remains byte-identical above.
def _expand_v12_logical_view_labels(page):
 assert keys(page,(*V12_KEYS,'view_labels')) and page['schema']==V12_SCHEMA, 'v12 envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v12 same one-page cap'
 declarations=page['view_labels']
 assert type(declarations) is list, 'v12 dictionary'
 labels=[];unique=set()
 for index,declaration in enumerate(declarations):
  assert type(declaration) is list and len(declaration)==2, 'v12 declaration arity'
  assert type(declaration[0]) is int and declaration[0]==index, 'v12 duplicate or noncontiguous index'
  label=declaration[1]
  assert type(label) is str and label not in unique, 'v12 duplicate or nonstring label'
  unique.add(label);labels.append(label)
 seen=set();expanded=0
 def validate(index):
  nonlocal expanded
  assert type(index) is int and 0<=index<len(labels), 'v12 unknown label index'
  if index not in seen:
   assert index==len(seen), 'v12 noncanonical first-use order'
   seen.add(index)
  expanded+=len(canonical(labels[index]))-1
  assert expanded<=SOURCE_CAP, 'v12 expanded label bound'
  return index
 # First pass bounds expansion without publishing even one expanded label.
 result=copy.deepcopy(page);v12_view_slots(result,validate)
 assert len(seen)==len(labels), 'v12 unreferenced declaration'
 v12_view_slots(result,lambda index:labels[index])
 del result['view_labels'];result['schema']=V11_SCHEMA
 return result

# Private V14 intermediate only; public V13 functions above retain exact caps.
def _expand_v13_logical_digest_table(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table')) and page['schema']==V13_SCHEMA, 'v13 envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v13 same one-page cap'
 declarations=page['digest_table']
 assert type(declarations) is list, 'v13 dictionary'
 unique=set()
 for value in declarations:
  v11_digest(value)
  assert value not in unique, 'v13 duplicate declaration'
  unique.add(value)
 result=copy.deepcopy(page);del result['digest_table'];result['schema']=V12_SCHEMA
 expanded=len(canonical(result));uses=[0]*len(declarations);next_index=0;literals=set()
 def index(value):
  assert type(value) is int and 0<=value<len(declarations), 'v13 unknown digest index'
  return value
 def validate(value):
  nonlocal expanded,next_index
  if type(value) is str:
   v11_digest(value)
   assert value not in unique and value not in literals, 'v13 uninterned or aliased digest'
   literals.add(value)
  else:
   position=index(value)
   if uses[position]==0:
    assert position==next_index, 'v13 noncanonical first-use order'
    next_index+=1
   uses[position]+=1;expanded+=46-len(canonical(value))
  assert expanded<=SOURCE_CAP, 'v13 expanded bound'
  return value
 v13_digest_slots(result,validate)
 assert all(count>=2 for count in uses), 'v13 declaration requires repeated use'
 v13_digest_slots(result,lambda value:value if type(value)is str else declarations[index(value)])
 assert len(canonical(result))==expanded and expanded<=SOURCE_CAP, 'v13 expanded bound'
 return result


def _encode_v13_logical_digest_table(page):
 assert keys(page,(*V12_KEYS,'view_labels')) and page['schema']==V12_SCHEMA, 'v13 input envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v13 logical input bound'
 result=copy.deepcopy(page);counts={}
 def count(value):
  v11_digest(value);counts[value]=counts.get(value,0)+1
  return value
 v13_digest_slots(result,count)
 indices={};table=[]
 def encode(value):
  if counts[value]<2:return value
  if value not in indices:indices[value]=len(table);table.append(value)
  return indices[value]
 v13_digest_slots(result,encode)
 result['schema']=V13_SCHEMA;result['digest_table']=table
 assert len(canonical(result))<=SOURCE_CAP, 'v13 same one-page cap'
 assert canonical(_expand_v13_logical_digest_table(result))==canonical(page), 'v13 ENTIRE V12 page inverse'
 return result


# V14 interns whole positional pin tails. Object pins/unknown metadata are opaque.
V14_SCHEMA = 'semaprax.finite-source-overlay-page.v14'
def v14_pin_slots(page, convert):
 def pin(value,named):
  if type(value) is dict:return value
  assert type(value) is list, 'v14 pin arity'
  offset=int(named)
  assert len(value) in (offset+1,offset+2,offset+3), 'v14 pin arity'
  return value[:offset]+convert(value[offset:])
 def row(value):
  assert type(value) is dict, 'v14 literal row'
  if 'current' in value:value['current']=pin(value['current'],False)
  if 'views' in value:
   assert type(value['views']) is list, 'v14 views'
   value['views']=[pin(view,True) for view in value['views']]
 def fragments(value):
  if value is None:return
  assert type(value) is list, 'v14 fragments'
  for fragment in value:
   assert type(fragment) is dict, 'v14 fragment row'
   if 'canonical_source' not in fragment:row(fragment)
 for group in ('replacements','additions'):
  assert type(page[group]) is list, 'v14 rows'
  for value in page[group]:
   assert type(value) is dict, 'v14 row'
   if 'old519_index' in value:
    assert group=='replacements' and keys(value,('old519_index',)), 'v14 indexed row'
    ref=value['old519_index']
    assert type(ref) is list and len(ref)==4, 'v14 old519 arity'
    ref[1]=pin(ref[1],False)
    assert type(ref[2]) is list, 'v14 views'
    ref[2]=[pin(view,True) for view in ref[2]]
    fragments(ref[3])
   else:
    row(value)
    if 'fragments' in value:fragments(value['fragments'])

def _v14_tail(value):
 assert type(value) is list and len(value) in (2,3), 'v14 tail arity'
 assert type(value[0]) is int and 0<=value[0]<=SOURCE_CAP, 'v14 tail length'
 # Full digest semantics are checked by logical V13; archives by unchanged older readers.
 assert type(value[1]) in (int,str), 'v14 tail digest type'
 return canonical(value)

def expand_v14_pin_tails(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V14_SCHEMA, 'v14 envelope'
 assert len(canonical(page))<=PAGE_CAP, 'v14 same one-page cap'
 declarations=page['pin_tails']
 assert type(declarations) is list, 'v14 dictionary'
 unique=set()
 for value in declarations:
  key=_v14_tail(value)
  assert key not in unique, 'v14 duplicate declaration'
  unique.add(key)
 result=copy.deepcopy(page);del result['pin_tails'];result['schema']=V13_SCHEMA
 uses=[0]*len(declarations);next_index=0;literals=set();expanded=len(canonical(result))
 def validate(value):
  nonlocal next_index,expanded
  if len(value)==1:
   position=value[0]
   assert type(position) is int and 0<=position<len(declarations), 'v14 unknown tail index'
   if uses[position]==0:
    assert position==next_index, 'v14 noncanonical first-use order'
    next_index+=1
   uses[position]+=1
   expanded+=len(canonical(declarations[position]))-len(canonical(value))
  else:
   key=_v14_tail(value)
   assert key not in unique and key not in literals, 'v14 uninterned or aliased tail'
   literals.add(key)
  assert expanded<=SOURCE_CAP, 'v14 expanded bound'
  return value
 v14_pin_slots(result,validate)
 assert all(count>=2 for count in uses), 'v14 declaration requires repeated use'
 assert expanded<=SOURCE_CAP, 'v14 expanded bound'
 v14_pin_slots(result,lambda value:copy.deepcopy(declarations[value[0]]) if len(value)==1 else value)
 assert len(canonical(result))==expanded, 'v14 expanded bound'
 _expand_v13_logical_digest_table(result)
 return result

def encode_v14_pin_tails(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table')) and page['schema']==V13_SCHEMA, 'v14 input envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v14 logical input bound'
 _expand_v13_logical_digest_table(page)
 result=copy.deepcopy(page);counts={}
 def count(value):
  key=_v14_tail(value);counts[key]=counts.get(key,0)+1
  return value
 v14_pin_slots(result,count)
 table=[];indices={}
 def encode(value):
  key=_v14_tail(value)
  if counts[key]<2:return value
  if key not in indices:indices[key]=len(table);table.append(copy.deepcopy(value))
  return [indices[key]]
 v14_pin_slots(result,encode)
 result['schema']=V14_SCHEMA;result['pin_tails']=table
 assert len(canonical(result))<=PAGE_CAP, 'v14 same one-page cap'
 assert canonical(expand_v14_pin_tails(result))==canonical(page), 'v14 ENTIRE V13 page inverse'
 return result

def encode_v14(page):
 return encode_v14_pin_tails(_encode_v13_logical_digest_table(page))

# Private V15 logical frontier; public V14 functions and wire caps remain exact.
def _expand_v14_logical_pin_tails(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V14_SCHEMA, 'v14 envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v14 same one-page cap'
 declarations=page['pin_tails']
 assert type(declarations) is list, 'v14 dictionary'
 unique=set()
 for value in declarations:
  key=_v14_tail(value)
  assert key not in unique, 'v14 duplicate declaration'
  unique.add(key)
 result=copy.deepcopy(page);del result['pin_tails'];result['schema']=V13_SCHEMA
 uses=[0]*len(declarations);next_index=0;literals=set();expanded=len(canonical(result))
 def validate(value):
  nonlocal next_index,expanded
  if len(value)==1:
   position=value[0]
   assert type(position) is int and 0<=position<len(declarations), 'v14 unknown tail index'
   if uses[position]==0:
    assert position==next_index, 'v14 noncanonical first-use order'
    next_index+=1
   uses[position]+=1
   expanded+=len(canonical(declarations[position]))-len(canonical(value))
  else:
   key=_v14_tail(value)
   assert key not in unique and key not in literals, 'v14 uninterned or aliased tail'
   literals.add(key)
  assert expanded<=SOURCE_CAP, 'v14 expanded bound'
  return value
 v14_pin_slots(result,validate)
 assert all(count>=2 for count in uses), 'v14 declaration requires repeated use'
 assert expanded<=SOURCE_CAP, 'v14 expanded bound'
 v14_pin_slots(result,lambda value:copy.deepcopy(declarations[value[0]]) if len(value)==1 else value)
 assert len(canonical(result))==expanded, 'v14 expanded bound'
 _expand_v13_logical_digest_table(result)
 return result


def _encode_v14_logical_pin_tails(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table')) and page['schema']==V13_SCHEMA, 'v14 input envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v14 logical input bound'
 _expand_v13_logical_digest_table(page)
 result=copy.deepcopy(page);counts={}
 def count(value):
  key=_v14_tail(value);counts[key]=counts.get(key,0)+1
  return value
 v14_pin_slots(result,count)
 table=[];indices={}
 def encode(value):
  key=_v14_tail(value)
  if counts[key]<2:return value
  if key not in indices:indices[key]=len(table);table.append(copy.deepcopy(value))
  return [indices[key]]
 v14_pin_slots(result,encode)
 result['schema']=V14_SCHEMA;result['pin_tails']=table
 assert len(canonical(result))<=SOURCE_CAP, 'v14 same one-page cap'
 assert canonical(_expand_v14_logical_pin_tails(result))==canonical(page), 'v14 ENTIRE V13 page inverse'
 return result


# Versioned V15 registry: source slots only; this is not a source allowlist.
V15_SCHEMA = 'semaprax.finite-source-overlay-page.v15'
V15_CODES = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefgh'
V15_SOURCE_PREFIXES = ('src/cleanup_plan/replay/ordinary_plan_history/comparison_owner/', 'src/cleanup_plan/replay/', 'src/workspace_graph/expected_projection/', 'src/cleanup_plan/replay/factored/canonical_shared/inline_singleton/', 'src/hir/validation/frame_reuse/', 'src/workspace_graph/expected_projection/shared_local_callees/', 'src/cleanup_plan/replay/path_join/', 'src/cleanup_plan/replay/ordinary_plan_history/completed_fork/', 'src/cleanup_plan/replay/ordinary_plan_history/comparison_owner/tests/tail_source/prepared_links/reachable_primitives/', 'src/source_reflows_merge/', 'src/cleanup_plan/replay/expression_facts/', 'tests/wasm/scalar_browser_ci_contract/', 'src/cleanup_plan/replay/skeleton_work/enumerated_prefix/', 'src/cleanup_plan/replay/factored/canonical_shared/inline_singleton/lexical_successors/frame_loop/', 'src/cleanup_plan/replay/expression_facts/receiving/retained/', 'src/cleanup_plan/replay/ordinary_plan_history/', 'src/hir/inspection/paid_nul/', 'src/cleanup_plan/replay/path_join/before_frontier/', 'src/cleanup_plan/replay/skeleton_work/', 'src/cleanup_plan/replay/path_join/selected/before_frontier/', 'src/workspace_graph/', 'src/bounded_output/', 'src/workspace_graph/expected_projection/borrowed_imports/typed/', 'src/cleanup_plan/replay/factored/', 'src/cleanup_plan/replay/continuation_storage/', 'src/cleanup_plan/replay/path_join/selected/frontier_tests/', 'src/source_reflows_merge/main_e177_overlay_digests_v13/', 'src/hir/validation/', 'src/codegen/native_owned_data_provider/', 'src/ast/program_source/', 'src/cleanup_plan/', 'src/workspace_graph/expected_projection/shared_local_callees/before903/', 'src/hir/resolve_expr/sort_keys/', 'src/workspace_graph/expected_projection/private_layout/', 'src/test_allocation_observer/', 'src/loan_plan/', 'src/cleanup_plan/replay/path_join/shared_insertions_before/', 'src/string_ops/conditions/', 'src/cli/help/authoring/', 'src/hir/lexical_exit/', 'src/bounded_output/stage_debits/route_debits/', 'src/literal_format/', 'src/hir/validation/scope_checkpoint/marks/', 'src/cleanup_plan/replay/ordinary_plan_history/comparison_owner/retained_main_289/')

def v15_source_slots(page, convert):
 def row(value):
  assert type(value) is dict, 'v15 literal row'
  if 'source' in value:value['source']=convert(value['source'])
 def fragments(values):
  if values is None:return
  assert type(values) is list, 'v15 fragments'
  for value in values:
   assert type(value) is dict, 'v15 fragment row'
   if 'canonical_source' not in value:row(value)
 for group in ('replacements','additions'):
  assert type(page[group]) is list, 'v15 rows'
  for value in page[group]:
   assert type(value) is dict, 'v15 row'
   if 'old519_index' in value:
    assert group=='replacements' and keys(value,('old519_index',)), 'v15 indexed row'
    ref=value['old519_index']
    assert type(ref) is list and len(ref)==4, 'v15 old519 arity'
    fragments(ref[3])
   else:
    row(value)
    if 'fragments' in value:fragments(value['fragments'])

def _v15_prefix(path):
 choices=[(len(prefix),index) for index,prefix in enumerate(V15_SOURCE_PREFIXES) if path.startswith(prefix)]
 return max(choices)[1] if choices else None

def _v15_source(value):
 assert type(value) is str, 'v15 source type'
 if ':' not in value:
  assert normal(value), 'v15 source path'
  assert _v15_prefix(value) is None, 'v15 uninterned source'
  return value
 assert len(value)>=3 and value[1]==':' and value[0] in V15_CODES, 'v15 source reference'
 index=V15_CODES.index(value[0]);path=V15_SOURCE_PREFIXES[index]+value[2:]
 assert normal(path), 'v15 expanded source path'
 assert _v15_prefix(path)==index, 'v15 noncanonical source prefix'
 return path

def expand_v15_source_paths(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V15_SCHEMA, 'v15 envelope'
 assert len(canonical(page))<=PAGE_CAP, 'v15 same one-page cap'
 result=copy.deepcopy(page);result['schema']=V14_SCHEMA
 expanded=len(canonical(result))
 def validate(value):
  nonlocal expanded
  path=_v15_source(value)
  expanded=expanded-len(canonical(value))+len(canonical(path))
  assert expanded<=SOURCE_CAP, 'v15 expanded bound'
  return value
 v15_source_slots(result,validate)
 assert expanded<=SOURCE_CAP, 'v15 expanded bound'
 v15_source_slots(result,_v15_source)
 assert len(canonical(result))==expanded, 'v15 expanded bound'
 _expand_v14_logical_pin_tails(result)
 return result

def encode_v15_source_paths(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V14_SCHEMA, 'v15 input envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v15 logical input bound'
 _expand_v14_logical_pin_tails(page)
 result=copy.deepcopy(page)
 def encode(value):
  assert type(value) is str and normal(value), 'v15 source path'
  index=_v15_prefix(value)
  return value if index is None else V15_CODES[index]+':'+value[len(V15_SOURCE_PREFIXES[index]):]
 v15_source_slots(result,encode);result['schema']=V15_SCHEMA
 assert len(canonical(result))<=PAGE_CAP, 'v15 same one-page cap'
 assert canonical(expand_v15_source_paths(result))==canonical(page), 'v15 ENTIRE V14 page inverse'
 return result

def encode_v15(page):
 return encode_v15_source_paths(_encode_v14_logical_pin_tails(_encode_v13_logical_digest_table(page)))


# Private V16 frontier; original public V15 functions and caps remain byte-exact.
def _expand_v15_logical_source_paths(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V15_SCHEMA, 'v15 envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v15 same one-page cap'
 result=copy.deepcopy(page);result['schema']=V14_SCHEMA
 expanded=len(canonical(result))
 def validate(value):
  nonlocal expanded
  path=_v15_source(value)
  expanded=expanded-len(canonical(value))+len(canonical(path))
  assert expanded<=SOURCE_CAP, 'v15 expanded bound'
  return value
 v15_source_slots(result,validate)
 assert expanded<=SOURCE_CAP, 'v15 expanded bound'
 v15_source_slots(result,_v15_source)
 assert len(canonical(result))==expanded, 'v15 expanded bound'
 _expand_v14_logical_pin_tails(result)
 return result
def _encode_v15_logical_source_paths(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V14_SCHEMA, 'v15 input envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v15 logical input bound'
 _expand_v14_logical_pin_tails(page)
 result=copy.deepcopy(page)
 def encode(value):
  assert type(value) is str and normal(value), 'v15 source path'
  index=_v15_prefix(value)
  return value if index is None else V15_CODES[index]+':'+value[len(V15_SOURCE_PREFIXES[index]):]
 v15_source_slots(result,encode);result['schema']=V15_SCHEMA
 assert len(canonical(result))<=SOURCE_CAP, 'v15 same one-page cap'
 assert canonical(_expand_v15_logical_source_paths(result))==canonical(page), 'v15 ENTIRE V14 page inverse'
 return result

V16_SCHEMA = 'semaprax.finite-source-overlay-page.v16'
_V16_ROW_KEYS = ('source','compiled','current','views')

def _v16_eligible(value):
 return keys(value,_V16_ROW_KEYS) or keys(value,(*_V16_ROW_KEYS,'fragments'))

def _v16_walk(page, inspect, publish=False, postorder=False):
 # Match V15's exact slot domain: only top-level rows own fragment slots.
 # A fragment row's own unknown fragments metadata is never traversed.
 def row(value, outer):
  if postorder:
   if outer and 'fragments' in value:fragments(value['fragments'])
   return inspect(value)
  changed=inspect(value)
  if outer and 'fragments' in changed:fragments(changed['fragments'])
  return changed
 def fragments(values):
  if values is None:return
  assert type(values) is list, 'v16 fragments'
  for index,value in enumerate(values):
   assert type(value) is dict, 'v16 fragment row'
   if 'canonical_source' not in value:
    changed=row(value,False)
    if publish:values[index]=changed
 for group in ('replacements','additions'):
  assert type(page[group]) is list, 'v16 rows'
  for index,value in enumerate(page[group]):
   assert type(value) is dict, 'v16 row'
   if 'old519_index' in value:
    assert group=='replacements' and keys(value,('old519_index',)), 'v16 indexed row'
    ref=value['old519_index']
    assert type(ref) is list and len(ref)==4, 'v16 old519 arity'
    fragments(ref[3])
   else:
    changed=row(value,True)
    if publish:page[group][index]=changed

def _v16_tuple(value):
 assert keys(value,('source_row',)), 'v16 row envelope'
 items=value['source_row']
 assert type(items) is list and len(items) in (4,5), 'v16 row arity'
 assert type(items[0]) is str and type(items[1]) is bool, 'v16 source/compiled type'
 assert type(items[2]) in (list,dict) and type(items[3]) is list, 'v16 current/views type'
 # Only a top-level row's fifth payload is a fragment domain; the walker
 # validates that domain. The same key inside a fragment row is opaque.
 return items

def _v16_overhead(arity):
 fields=(*_V16_ROW_KEYS,'fragments')[:arity]
 # All payloads occur exactly once. Only fixed field names and punctuation expand.
 return 2+sum(len(canonical(key)) for key in fields)+(arity-1)-(len(b'{"source_row":[]}')+arity-1)

def expand_v16_source_rows(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V16_SCHEMA, 'v16 envelope'
 assert len(canonical(page))<=PAGE_CAP, 'v16 same one-page cap'
 expanded=len(canonical(page))
 def validate(value):
  nonlocal expanded
  if not keys(value,('source_row',)):
   assert not _v16_eligible(value), 'v16 literal row alias'
   return value
  items=_v16_tuple(value)
  expanded+=_v16_overhead(len(items))
  assert expanded<=SOURCE_CAP, 'v16 expanded bound'
  # A borrowed temporary dictionary permits traversal of the fragments only;
  # it does not copy any payload or publish an expanded source row.
  return {'fragments':items[4]} if len(items)==5 else {}
 _v16_walk(page,validate)
 assert expanded<=SOURCE_CAP, 'v16 expanded bound'
 result=copy.deepcopy(page);result['schema']=V15_SCHEMA
 def decode(value):
  if not keys(value,('source_row',)):return value
  items=_v16_tuple(value)
  return dict(zip((*_V16_ROW_KEYS,'fragments'),items))
 _v16_walk(result,decode,True)
 assert len(canonical(result))==expanded, 'v16 expanded bound'
 _expand_v15_logical_source_paths(result)
 return result

def encode_v16_source_rows(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V15_SCHEMA, 'v16 input envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v16 logical input bound'
 _expand_v15_logical_source_paths(page)
 result=copy.deepcopy(page)
 def encode(value):
  if not _v16_eligible(value):return value
  assert type(value['source']) is str and type(value['compiled']) is bool, 'v16 source/compiled type'
  assert type(value['current']) in (list,dict) and type(value['views']) is list, 'v16 current/views type'
  return {'source_row':[value[key] for key in (*_V16_ROW_KEYS,'fragments') if key in value]}
 _v16_walk(result,encode,True,True);result['schema']=V16_SCHEMA
 assert len(canonical(result))<=PAGE_CAP, 'v16 same one-page cap'
 assert canonical(expand_v16_source_rows(result))==canonical(page), 'v16 ENTIRE V15 page inverse'
 return result

def encode_v16(page):
 return encode_v16_source_rows(_encode_v15_logical_source_paths(_encode_v14_logical_pin_tails(_encode_v13_logical_digest_table(page))))

# V17 removes only the redundant V16 row-envelope key at its closed row slots.
# All public V16 entry points and their original wire cap stay unchanged.
V17_SCHEMA = 'semaprax.finite-source-overlay-page.v17'

def _v17_walk(page, inspect, publish=False, postorder=False):
 def row(value,outer):
  assert type(value) in (dict,list), 'v17 row type'
  def fragments_from(item):
   if type(item) is list:
    _v17_tuple(item)
    if len(item)==5:fragments(item[4])
   elif 'fragments' in item:fragments(item['fragments'])
  if postorder:
   if outer:fragments_from(value)
   return inspect(value)
  changed=inspect(value)
  if outer:fragments_from(changed)
  return changed
 def fragments(values):
  if values is None:return
  assert type(values) is list, 'v17 fragments'
  for index,value in enumerate(values):
   assert type(value) in (dict,list), 'v17 fragment row'
   if type(value) is list or 'canonical_source' not in value:
    changed=row(value,False)
    if publish:values[index]=changed
 for group in ('replacements','additions'):
  assert type(page[group]) is list, 'v17 rows'
  for index,value in enumerate(page[group]):
   if type(value) is dict and 'old519_index' in value:
    assert group=='replacements' and keys(value,('old519_index',)), 'v17 indexed row'
    ref=value['old519_index']
    assert type(ref) is list and len(ref)==4, 'v17 old519 arity'
    fragments(ref[3])
   else:
    changed=row(value,True)
    if publish:page[group][index]=changed

def _v17_tuple(items):
 assert type(items) is list and len(items) in (4,5), 'v17 row arity'
 assert type(items[0]) is str and type(items[1]) is int and items[1] in (0,1), 'v17 source/compiled type'
 assert type(items[2]) in (list,dict) and type(items[3]) is list, 'v17 current/views type'
 return items

def expand_v17_source_rows(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V17_SCHEMA, 'v17 envelope'
 expanded=len(canonical(page))
 assert expanded<=PAGE_CAP, 'v17 same one-page cap'
 def validate(value):
  nonlocal expanded
  if type(value) is dict:
   assert not _v16_eligible(value) and not keys(value,('source_row',)), 'v17 literal row alias'
   return value
  items=_v17_tuple(value)
  expanded+=_v16_overhead(len(items))+len(b'{"source_row":[]}')-2+(4 if items[1]==0 else 3)
  assert expanded<=SOURCE_CAP, 'v17 expanded bound'
  return {'fragments':items[4]} if len(items)==5 else {}
 _v17_walk(page,validate)
 assert expanded<=SOURCE_CAP, 'v17 expanded bound'
 result=copy.deepcopy(page);result['schema']=V15_SCHEMA
 def decode(value):
  if type(value) is dict:return value
  items=_v17_tuple(value)
  decoded=dict(zip((*_V16_ROW_KEYS,'fragments'),items))
  decoded['compiled']=items[1]==1
  return decoded
 _v17_walk(result,decode,True)
 assert len(canonical(result))==expanded, 'v17 expanded bound'
 _expand_v15_logical_source_paths(result)
 return result

def encode_v17_source_rows(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V15_SCHEMA, 'v17 input envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v17 logical input bound'
 _expand_v15_logical_source_paths(page)
 result=copy.deepcopy(page)
 def encode(value):
  if not _v16_eligible(value):
   assert not keys(value,('source_row',)), 'v17 literal row alias'
   return value
  assert type(value['compiled']) is bool, 'v17 source/compiled type'
  items=[value[key] for key in (*_V16_ROW_KEYS,'fragments') if key in value]
  items[1]=int(items[1])
  return _v17_tuple(items)
 _v16_walk(result,encode,True,True);result['schema']=V17_SCHEMA
 assert len(canonical(result))<=PAGE_CAP, 'v17 same one-page cap'
 assert canonical(expand_v17_source_rows(result))==canonical(page), 'v17 ENTIRE V15 page inverse'
 return result

def encode_v17(page):
 return encode_v17_source_rows(_encode_v15_logical_source_paths(_encode_v14_logical_pin_tails(_encode_v13_logical_digest_table(page))))


# V11_VIEW_NAMES_BEGIN: only packed named-view tuple slots participate.
V11_SCHEMA = 'semaprax.finite-source-overlay-page.v11'
def v11_names_slots(page, convert):
 result=copy.deepcopy(page)
 def views(value):
  assert type(value) is list, 'v11 views'
  for view in value:
   if type(view) is list:
    assert view, 'v11 named tuple'
    view[0]=convert(view[0])
 def row(value):
  assert type(value) is dict, 'v11 literal row'
  if 'views' in value:views(value['views'])
 def fragments(value):
  if value is None:return
  assert type(value) is list, 'v11 fragments'
  for fragment in value:
   assert type(fragment) is dict, 'v11 fragment row'
   if 'canonical_source' not in fragment:row(fragment)
 for group in ('replacements','additions'):
  assert type(result[group]) is list, 'v11 rows'
  for value in result[group]:
   assert type(value) is dict, 'v11 row'
   if 'old519_index' in value:
    assert group=='replacements' and keys(value,('old519_index',)), 'v11 indexed row'
    reference=value['old519_index']
    assert type(reference) is list and len(reference)==4, 'v11 old519 arity'
    views(reference[2]);fragments(reference[3])
   else:
    row(value)
    if 'fragments' in value:fragments(value['fragments'])
 return result

def expand_v11_names(envelope):
 assert keys(envelope,('schema','names','page')) and envelope['schema']==V11_SCHEMA, 'v11 envelope'
 assert len(canonical(envelope))<=PAGE_CAP, 'v11 wire cap'
 names=envelope['names'];assert type(names) is list and all(type(n) is str for n in names), 'v11 names'
 assert names==sorted(set(names)), 'v11 unique sorted names'
 page=envelope['page'];assert type(page) is dict and page.get('schema')==V10_SCHEMA, 'v11 inner schema'
 sizes=[len(canonical(n)) for n in names];used=set();materialized=0
 def name(value):
  nonlocal materialized
  if type(value) is int:
   assert 0<=value<len(names), 'v11 name index'
   index=value;size=sizes[index];value=names[index];used.add(index)
  else:
   assert type(value) is str, 'v11 literal name'
   size=len(canonical(value))
  materialized+=size;assert materialized<=PAGE_CAP, 'v11 materialized name cap'
  return value
 result=v11_names_slots(page,name)
 assert used==set(range(len(names))), 'v11 unused names'
 return result

def encode_v11_names(page):
 assert type(page) is dict and page.get('schema')==V10_SCHEMA, 'v11 encoding schema'
 counts={}
 def count(name):
  assert type(name) is str, 'v11 encoding name'
  counts[name]=counts.get(name,0)+1;return name
 v11_names_slots(page,count)
 names=sorted(n for n,count in counts.items() if count>1);indices={n:i for i,n in enumerate(names)}
 encoded=v11_names_slots(page,lambda name:indices.get(name,name))
 result=dict(schema=V11_SCHEMA,names=names,page=encoded)
 assert canonical(expand_v11_names(result))==canonical(page), 'v11 ENTIRE V10 page inverse'
 assert len(canonical(result))<=PAGE_CAP, 'v11 same wire cap'
 return result

def encode_v11_pins(before,policy,page):
 assert page['schema']==V9_SCHEMA, 'v11 encoding predecessor'
 intermediate=transform_v10_pin_slots(page,before,policy,True);intermediate['schema']=V10_SCHEMA
 assert canonical(expand_v10_pins(before,policy,intermediate))==canonical(page), 'v11 ENTIRE V9 intermediate inverse'
 return encode_v11_names(intermediate)
# V11_VIEW_NAMES_END

# OPT933: these public wire shapes share one historical schema spelling.
# Internal V12--V17 readers still call the complete original digest reader.
def expand_v11_compatible(page):
 assert type(page) is dict and page.get('schema')==V11_SCHEMA, 'v11 compatible schema'
 if keys(page,('schema','names','page')):
  return expand_v11_names(page)
 assert keys(page,('schema','index','total_pages','predecessor','replacements','additions','archive_prefixes')), 'v11 compatible envelope'
 return expand_v11_digest_pins(page)

# Direct public V10 also has two independently retained historical wire forms.
# Their exact complete outer shapes select provenance, never field absence.
def expand_v10_public_compatible(before,policy,page):
 assert type(page) is dict and page.get('schema')==V10_SCHEMA, 'v10 compatible schema'
 if keys(page,('schema','index','total_pages','predecessor','replacements','additions','archive_prefixes')):
  return expand_v10_archive_prefixes(page)
 assert keys(page,('schema','index','total_pages','predecessor','replacements','additions')), 'v10 compatible envelope'
 return expand_v10_pins(before,policy,page)

# OPT934: integer references only in the original top-level fragment slots.
V18_SCHEMA = 'semaprax.finite-source-overlay-page.v18'
def _v18_walk(page, row, reference, publish=False):
 def fragments(values):
  if values is None:return
  assert type(values) is list, 'v18 fragments'
  for index,value in enumerate(values):
   if type(value) is int or type(value) is bool or type(value) is float or (type(value) is dict and 'canonical_source' in value):changed=reference(value)
   else:
    assert type(value) in (dict,list), 'v18 fragment row'
    changed=row(value)
   if publish:values[index]=changed
 for group in ('replacements','additions'):
  assert type(page[group]) is list, 'v18 rows'
  for index,value in enumerate(page[group]):
   if type(value) is dict and 'old519_index' in value:
    assert group=='replacements' and keys(value,('old519_index',)), 'v18 indexed row'
    ref=value['old519_index'];assert type(ref) is list and len(ref)==4, 'v18 old519 arity'
    fragments(ref[3])
   else:
    assert type(value) in (dict,list), 'v18 row type'
    changed=row(value)
    if type(changed) is list:
     _v17_tuple(changed)
     if len(changed)==5:fragments(changed[4])
    elif 'fragments' in changed:fragments(changed['fragments'])
    if publish:page[group][index]=changed

def _v18_index(value, total):
 assert type(value) is int and 519<=value<total, 'v18 canonical addition index'
 return value

def _v18_preflight(page, limit):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V18_SCHEMA, 'v18 envelope'
 expanded=len(canonical(page));assert expanded<=PAGE_CAP, 'v18 same one-page cap'
 assert type(page['additions']) is list, 'v18 rows'
 total=519+len(page['additions'])
 def bound(amount):
  nonlocal expanded
  expanded+=amount;assert expanded<=min(limit,SOURCE_CAP), 'v18 expanded bound'
 def row(value):
  if type(value) is dict:
   assert not _v16_eligible(value) and not keys(value,('source_row',)), 'v18 literal row alias'
  else:
   items=_v17_tuple(value)
   bound(_v16_overhead(len(items))+len(b'{"source_row":[]}')-2+(4 if items[1]==0 else 3))
  return value
 def reference(value):
  if type(value) is dict:
   if keys(value,('canonical_source',)) and type(value['canonical_source']) is not str:
    _v18_index(value['canonical_source'],total);assert False, 'v18 wrapped integer alias'
  else:_v18_index(value,total);bound(21)
  return value
 _v18_walk(page,row,reference)
 assert expanded<=min(limit,SOURCE_CAP), 'v18 expanded bound'
 return expanded

def expand_v18_fragment_refs(page):
 expanded=_v18_preflight(page,SOURCE_CAP)
 result=copy.deepcopy(page);result['schema']=V15_SCHEMA
 def decode(value):
  if type(value) is dict:return value
  items=_v17_tuple(value);value=dict(zip((*_V16_ROW_KEYS,'fragments'),items));value['compiled']=items[1]==1;return value
 _v18_walk(result,decode,lambda value:{'canonical_source':value} if type(value) is int else value,True)
 assert len(canonical(result))==expanded, 'v18 expanded bound'
 _expand_v15_logical_source_paths(result)
 return result

def encode_v18_fragment_refs(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V15_SCHEMA, 'v18 input envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v18 logical input bound'
 _expand_v15_logical_source_paths(page)
 result=copy.deepcopy(page)
 def row(value):
  if not _v16_eligible(value):
   assert not keys(value,('source_row',)), 'v18 literal row alias'
   return value
  assert type(value['compiled']) is bool, 'v18 source/compiled type'
  items=[value[key] for key in (*_V16_ROW_KEYS,'fragments') if key in value];items[1]=int(items[1]);return _v17_tuple(items)
 _v16_walk(result,row,True,True)
 total=519+len(result['additions'])
 def reference(value):
  assert type(value) is dict, 'v18 literal integer alias'
  if keys(value,('canonical_source',)) and type(value['canonical_source']) is not str:return _v18_index(value['canonical_source'],total)
  return value
 _v18_walk(result,lambda value:value,reference,True);result['schema']=V18_SCHEMA
 assert len(canonical(result))<=PAGE_CAP, 'v18 same one-page cap'
 assert canonical(expand_v18_fragment_refs(result))==canonical(page), 'v18 ENTIRE V15 page inverse'
 return result

def encode_v18(page):
 return encode_v18_fragment_refs(_encode_v15_logical_source_paths(_encode_v14_logical_pin_tails(_encode_v13_logical_digest_table(page))))

# V19 is an explicit metadata successor; it grants no source or archive authority.
import re
V19_SCHEMA = 'semaprax.finite-source-overlay-page.v19'
_V19_SOURCE = 'src/workspace_graph/expected_projection/borrowed_imports.rs'
_V19_OWNER = 'src/workspace_graph/expected_projection.rs'
_V19_INDEX = 389
_V19_DECLARATION = ('#[path = "expected_projection/borrowed_imports.rs"]\n'
                    'pub(in crate::workspace_graph) mod borrowed_imports;\n')

def _v19_descriptor(entry):
 assert keys(entry, ('source','prior_row_sha256','current','registration')), 'v19 single successor'
 assert entry['source']==_V19_SOURCE, 'v19 admitted source'
 digest=entry['prior_row_sha256']
 assert type(digest) is str and re.fullmatch('[0-9a-f]{64}',digest), 'v19 prior row digest'
 for value in (entry['current'],entry['registration'].get('current') if type(entry['registration']) is dict else None):
  assert keys(value, ('length','sha256','archive')), 'v19 current pin'
  pin(value);assert value['archive']=='e/'+value['sha256'], 'v19 exact immutable archive'
 registration=entry['registration']
 assert keys(registration, ('owner','current','start','text')), 'v19 registration fields'
 assert registration['owner']==_V19_OWNER, 'v19 admitted owner'
 assert type(registration['start']) is int and 2<=registration['start']<=SOURCE_CAP, 'v19 declaration start'
 assert registration['text']==_V19_DECLARATION, 'v19 exact declaration'
 assert registration['start']+len(registration['text'].encode())<=registration['current']['length'], 'v19 declaration bound'
 return entry

def _v19_successor(page):
 assert len(canonical(page)) <= PAGE_CAP, 'v19 same one-page cap'
 assert keys(page, ('schema','compiled_successor','page')) and page['schema']==V19_SCHEMA, 'v19 envelope'
 inner=page['page']
 assert type(inner) is dict and inner.get('schema') in (V18_SCHEMA,V19_INDEXED_SCHEMA), 'v19 complete v18 page'
 if inner['schema']==V19_INDEXED_SCHEMA:_v19_indexed_preflight(inner,SOURCE_CAP)
 entry=page['compiled_successor']
 if type(entry)is list:
  assert len(entry)==7 and entry[0]=='m', 'v19 compact singleton'
  for index in (1,3,5):assert type(entry[index])is str and re.fullmatch('[0-9a-f]{64}',entry[index]), 'v19 compact digest'
  for index in (2,4,6):assert type(entry[index])is int, 'v19 compact integer'
  for index in (2,4):assert 0<=entry[index]<=SOURCE_CAP, 'v19 compact length'
  assert 2<=entry[6]<=SOURCE_CAP and entry[6]+len(_V19_DECLARATION.encode())<=entry[4], 'v19 compact declaration bound'
  entry={'source':_V19_SOURCE,'prior_row_sha256':entry[1],
         'current':{'length':entry[2],'sha256':entry[3],'archive':'e/'+entry[3]},
         'registration':{'owner':_V19_OWNER,'current':{'length':entry[4],'sha256':entry[5],'archive':'e/'+entry[5]},'start':entry[6],'text':_V19_DECLARATION}}
 return _v19_descriptor(entry)

def authenticate_v19_registration(overlay,page):
 entry=_v19_successor(page);registration=entry['registration']
 assert callable(overlay.compiled_current), 'v19 trusted registration binding required'
 for source,current in ((entry['source'],entry['current']),(registration['owner'],registration['current'])):
  expected=overlay.compiled_current(source)
  assert keys(expected,('length','sha256')) and expected=={key:current[key]for key in('length','sha256')}, 'v19 stale trusted current binding'
 source=overlay.current({'source':entry['source'],'compiled':True,'current':entry['current'],'views':[]})
 owner=overlay.current({'source':registration['owner'],'compiled':True,'current':registration['current'],'views':[]})
 assert type(owner) is bytes and type(source) is bytes, 'v19 ordinary current bytes'
 literal=registration['text'].encode();start=registration['start']
 assert owner.count(literal)==1 and owner[start:start+len(literal)]==literal, 'v19 actual declaration span'
 # The exact two-line declaration must begin after a blank line. An adjacent
 # cfg/test attribute or a declaration embedded in another line cannot qualify.
 assert owner[start-2:start]==b'\n\n', 'v19 declaration attribute boundary'
 return entry

def compose_v19(before,policy,page):
 entry=_v19_successor(page)
 assert keys(policy, ('schema','page','predecessor','replacements','additions','new_fragment_edges')), 'v19 policy fields'
 assert policy['schema']=='semaprax.finite-source-overlay-policy.v2', 'v19 policy schema'
 assert policy['replacements'].count(entry['source'])==1, 'v19 explicit replacement'
 assert page['page'].get('predecessor')==policy['predecessor'], 'v19 original predecessor'
 assert H(canonical(before))==policy['predecessor']['logical_sha256'], 'v19 original base digest'
 assert before['source_cap']==SOURCE_CAP and len(before['rows'])==policy['predecessor']['rows']==519, 'v19 original base shape'
 assert before['rows'][_V19_INDEX]['source']==entry['source'], 'v19 original source position'
 original=before['rows'][_V19_INDEX]
 assert original['compiled'] is False and H(canonical(original))==entry['prior_row_sha256'], 'v19 entire old false row'
 derived=copy.deepcopy(before);derived['rows'][_V19_INDEX]['compiled']=True
 inverse=copy.deepcopy(derived);inverse['rows'][_V19_INDEX]['compiled']=False
 assert canonical(inverse)==canonical(before), 'v19 ENTIRE original base inverse'
 adjusted_policy=copy.deepcopy(policy);adjusted_page=copy.deepcopy(page['page'])
 adjusted_policy['predecessor']['logical_sha256']=H(canonical(derived))
 adjusted_page['predecessor']=copy.deepcopy(adjusted_policy['predecessor'])
 if adjusted_page['schema']==V19_INDEXED_SCHEMA:
  adjusted_page=_expand_v12_logical_view_labels(_expand_v13_logical_digest_table(_expand_v14_logical_pin_tails(_expand_v15_logical_source_paths(expand_v19_indexed_fragment_refs(adjusted_page)))))
 # The old decoder still owns every view, unknown-field, order, fragment,
 # whole-row inverse and cap check. The derived base is never physical history.
 result=compose_values(derived,adjusted_policy,adjusted_page)
 rows={row['source']:row for row in result['rows']}
 assert len(rows)==len(result['rows']), 'v19 canonical unique rows'
 assert rows[entry['source']]['compiled'] is True and rows[entry['source']]['current']==entry['current'], 'v19 successor current'
 owner=rows[entry['registration']['owner']]
 assert owner['compiled'] is True and owner['current']==entry['registration']['current'], 'v19 owner current'
 inverse=copy.deepcopy(result);inverse['rows']=copy.deepcopy(before['rows'])
 assert canonical(inverse)==canonical(before), 'v19 complete predecessor object inverse'
 return result

def encode_v19(page,compiled_successor):
 entry=_v19_descriptor(compiled_successor);registration=entry['registration']
 if page.get('schema')==V19_INDEXED_SCHEMA:_v19_indexed_preflight(page,SOURCE_CAP)
 compact=['m',entry['prior_row_sha256'],entry['current']['length'],entry['current']['sha256'],registration['current']['length'],registration['current']['sha256'],registration['start']]
 result={'schema':V19_SCHEMA,'compiled_successor':compact,'page':copy.deepcopy(page)}
 restored=_v19_successor(result)
 assert canonical(result['page'])==canonical(page) and canonical(restored)==canonical(compiled_successor), 'v19 ENTIRE inputs retained'
 return result

# The indexed V19 inner wire retains public V18 byte bounds and bodies above.
V19_INDEXED_SCHEMA = 'semaprax.finite-source-overlay-page.v19-indexed'
def _v19_source_preflight(page, limit):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V18_SCHEMA, 'v18 envelope'
 expanded=len(canonical(page));assert expanded<=SOURCE_CAP, 'v19 restored logical source bound'
 assert type(page['additions']) is list, 'v18 rows'
 total=519+len(page['additions'])
 def bound(amount):
  nonlocal expanded
  expanded+=amount;assert expanded<=min(limit,SOURCE_CAP), 'v18 expanded bound'
 def row(value):
  if type(value) is dict:
   assert not _v16_eligible(value) and not keys(value,('source_row',)), 'v18 literal row alias'
  else:
   items=_v17_tuple(value)
   bound(_v16_overhead(len(items))+len(b'{"source_row":[]}')-2+(4 if items[1]==0 else 3))
  return value
 def reference(value):
  if type(value) is dict:
   if keys(value,('canonical_source',)) and type(value['canonical_source']) is not str:
    _v18_index(value['canonical_source'],total);assert False, 'v18 wrapped integer alias'
  else:_v18_index(value,total);bound(21)
  return value
 _v18_walk(page,row,reference)
 assert expanded<=min(limit,SOURCE_CAP), 'v18 expanded bound'
 return expanded

def _expand_v19_restored_fragment_refs(page):
 expanded=_v19_source_preflight(page,SOURCE_CAP)
 result=copy.deepcopy(page);result['schema']=V15_SCHEMA
 def decode(value):
  if type(value) is dict:return value
  items=_v17_tuple(value);value=dict(zip((*_V16_ROW_KEYS,'fragments'),items));value['compiled']=items[1]==1;return value
 _v18_walk(result,decode,lambda value:{'canonical_source':value} if type(value) is int else value,True)
 assert len(canonical(result))==expanded, 'v18 expanded bound'
 _expand_v15_logical_source_paths(result)
 return result

def _encode_v19_source_fragment_refs(page):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V15_SCHEMA, 'v18 input envelope'
 assert len(canonical(page))<=SOURCE_CAP, 'v18 logical input bound'
 _expand_v15_logical_source_paths(page)
 result=copy.deepcopy(page)
 def row(value):
  if not _v16_eligible(value):
   assert not keys(value,('source_row',)), 'v18 literal row alias'
   return value
  assert type(value['compiled']) is bool, 'v18 source/compiled type'
  items=[value[key] for key in (*_V16_ROW_KEYS,'fragments') if key in value];items[1]=int(items[1]);return _v17_tuple(items)
 _v16_walk(result,row,True,True)
 total=519+len(result['additions'])
 def reference(value):
  assert type(value) is dict, 'v18 literal integer alias'
  if keys(value,('canonical_source',)) and type(value['canonical_source']) is not str:return _v18_index(value['canonical_source'],total)
  return value
 _v18_walk(result,lambda value:value,reference,True);result['schema']=V18_SCHEMA
 assert len(canonical(result))<=SOURCE_CAP, 'v19 restored logical source bound'
 assert canonical(_expand_v19_restored_fragment_refs(result))==canonical(page), 'v18 ENTIRE V15 page inverse'
 return result

def _v19_indexed_walk(page, row, reference, old519, publish=False):
 def fragments(values):
  if values is None:return
  assert type(values) is list, 'v18 fragments'
  for index,value in enumerate(values):
   if type(value) is int or type(value) is bool or type(value) is float or (type(value) is dict and 'canonical_source' in value):changed=reference(value)
   else:
    assert type(value) in (dict,list), 'v18 fragment row'
    changed=row(value)
   if publish:values[index]=changed
 for group in ('replacements','additions'):
  assert type(page[group]) is list, 'v18 rows'
  for index,value in enumerate(page[group]):
   assert not (type(value) is dict and 'old519_index' in value), 'v19 indexed wrapped old519 alias'
   compact=type(value) is list and bool(value) and type(value[0]) in (int,bool,float)
   if compact:
    assert group=='replacements', 'v19 indexed addition alias'
    assert len(value)==4 and type(value[0]) is int and 0<=value[0]<519, 'v19 indexed old519 reference'
    old519();fragments(value[3])
    if publish:page[group][index]={'old519_index':value}
   else:
    assert type(value) in (dict,list), 'v18 row type'
    changed=row(value)
    if type(changed) is list:
     _v17_tuple(changed)
     if len(changed)==5:fragments(changed[4])
    elif 'fragments' in changed:fragments(changed['fragments'])
    if publish:page[group][index]=changed

def _v19_indexed_preflight(page, limit):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V19_INDEXED_SCHEMA, 'v18 envelope'
 physical=len(canonical(page));assert physical<=PAGE_CAP, 'v19 indexed same one-page cap'
 expanded=physical+len(V18_SCHEMA)-len(V19_INDEXED_SCHEMA)
 assert type(page['additions']) is list, 'v18 rows'
 total=519+len(page['additions'])
 def bound(amount):
  nonlocal expanded
  expanded+=amount;assert expanded<=min(limit,SOURCE_CAP), 'v18 expanded bound'
 def row(value):
  if type(value) is dict:
   assert not _v16_eligible(value) and not keys(value,('source_row',)), 'v18 literal row alias'
  else:
   items=_v17_tuple(value)
   bound(_v16_overhead(len(items))+len(b'{"source_row":[]}')-2+(4 if items[1]==0 else 3))
  return value
 def reference(value):
  if type(value) is dict:
   if keys(value,('canonical_source',)) and type(value['canonical_source']) is not str:
    _v18_index(value['canonical_source'],total);assert False, 'v18 wrapped integer alias'
  else:_v18_index(value,total);bound(21)
  return value
 _v19_indexed_walk(page,row,reference,lambda:bound(17))
 assert expanded<=min(limit,SOURCE_CAP), 'v18 expanded bound'
 return expanded

def expand_v19_indexed_fragment_refs(page):
 expanded=_v19_indexed_preflight(page,SOURCE_CAP)
 result=copy.deepcopy(page);result['schema']=V15_SCHEMA
 def decode(value):
  if type(value) is dict:return value
  items=_v17_tuple(value);value=dict(zip((*_V16_ROW_KEYS,'fragments'),items));value['compiled']=items[1]==1;return value
 _v19_indexed_walk(result,decode,lambda value:{'canonical_source':value} if type(value) is int else value,lambda:None,True)
 assert len(canonical(result))==expanded, 'v18 expanded bound'
 _expand_v15_logical_source_paths(result)
 return result

def encode_v19_indexed_inner(page):
 logical=_encode_v15_logical_source_paths(_encode_v14_logical_pin_tails(_encode_v13_logical_digest_table(page)))
 restored=_encode_v19_source_fragment_refs(logical)
 result=copy.deepcopy(restored);result['schema']=V19_INDEXED_SCHEMA
 for index,value in enumerate(result['replacements']):
  if type(value) is dict and 'old519_index' in value:
   assert keys(value,('old519_index',)), 'v19 indexed old519 fields'
   items=value['old519_index'];assert type(items)is list and len(items)==4 and type(items[0])is int and 0<=items[0]<519, 'v19 indexed old519 reference'
   result['replacements'][index]=items
 assert len(canonical(result))<=PAGE_CAP, 'v19 indexed same one-page cap'
 assert canonical(expand_v19_indexed_fragment_refs(result))==canonical(logical), 'v19 indexed ENTIRE logical inverse'
 return result

# V20 changes only two closed dictionary slots; V18/V19 bodies stay intact.
V20_SCHEMA = 'semaprax.finite-source-overlay-page.v20'
V20_COMPACT_SCHEMA = 'semaprax.finite-source-overlay-page.v20-compact'
def _v20_tail_digest(page,tail):
 value=tail[1]
 if type(value)is int:
  table=page['digest_table'];assert type(table)is list and 0<=value<len(table), 'v20 digest index'
  value=table[value]
 return v11_digest(value)

def _v20_table_delta(page):
 labels=page['view_labels'];tails=page['pin_tails'];prefixes=page['archive_prefixes']
 assert type(labels)is list and type(tails)is list and type(prefixes)is list, 'v20 dictionaries'
 assert all(type(label)is str for label in labels) and len(set(labels))==len(labels), 'v20 sequential labels'
 delta=sum(len(str(index))+3 for index in range(len(labels)))
 for tail in tails:
  _v14_tail(tail);sha=_v20_tail_digest(page,tail)
  if len(tail)==3:
   archive=tail[2]
   if type(archive)is int:
    assert 0<=archive<len(prefixes), 'v20 archive prefix index'
    delta+=73
   elif type(archive)is list:
    assert len(archive)==2 and type(archive[0])is int and 0<=archive[0]<len(prefixes) and type(archive[1])is str, 'v20 archive pair'
    assert archive[1]!=sha+'.txt', 'v20 typed archive literal alias'
   else:assert type(archive)is str, 'v20 archive type'
 return delta

def _v20_preflight(page, limit, transport_cap=PAGE_CAP):
 assert keys(page,(*V12_KEYS,'view_labels','digest_table','pin_tails')) and page['schema']==V20_COMPACT_SCHEMA, 'v18 envelope'
 physical=len(canonical(page));assert physical<=transport_cap, 'v20 same one-page cap'
 expanded=physical+len(V18_SCHEMA)-len(V20_COMPACT_SCHEMA)+_v20_table_delta(page)
 assert type(page['additions']) is list, 'v18 rows'
 total=519+len(page['additions'])
 def bound(amount):
  nonlocal expanded
  expanded+=amount;assert expanded<=min(limit,SOURCE_CAP), 'v18 expanded bound'
 def row(value):
  if type(value) is dict:
   assert not _v16_eligible(value) and not keys(value,('source_row',)), 'v18 literal row alias'
  else:
   items=_v17_tuple(value)
   bound(_v16_overhead(len(items))+len(b'{"source_row":[]}')-2+(4 if items[1]==0 else 3))
  return value
 def reference(value):
  if type(value) is dict:
   if keys(value,('canonical_source',)) and type(value['canonical_source']) is not str:
    _v18_index(value['canonical_source'],total);assert False, 'v18 wrapped integer alias'
  else:_v18_index(value,total);bound(21)
  return value
 _v19_indexed_walk(page,row,reference,lambda:bound(17))
 assert expanded<=min(limit,SOURCE_CAP), 'v18 expanded bound'
 return expanded

def _v20_restore_tables(result):
 result['view_labels']=[[index,label]for index,label in enumerate(result['view_labels'])]
 for tail in result['pin_tails']:
  if len(tail)==3 and type(tail[2])is int:tail[2]=[tail[2],_v20_tail_digest(result,tail)+'.txt']

def expand_v20_compact_fragment_refs(page, transport_cap=PAGE_CAP):
 expanded=_v20_preflight(page,SOURCE_CAP,transport_cap)
 result=copy.deepcopy(page);_v20_restore_tables(result);result['schema']=V15_SCHEMA
 def decode(value):
  if type(value)is dict:return value
  items=_v17_tuple(value);value=dict(zip((*_V16_ROW_KEYS,'fragments'),items));value['compiled']=items[1]==1;return value
 _v19_indexed_walk(result,decode,lambda value:{'canonical_source':value}if type(value)is int else value,lambda:None,True)
 assert len(canonical(result))==expanded, 'v18 expanded bound'
 _expand_v12_logical_view_labels(_expand_v13_logical_digest_table(_expand_v14_logical_pin_tails(_expand_v15_logical_source_paths(result))))
 return result

def _v20_compact_tables(result):
 labels=result['view_labels'];assert type(labels)is list, 'v20 dictionaries'
 for index,item in enumerate(labels):assert type(item)is list and len(item)==2 and type(item[0])is int and item[0]==index and type(item[1])is str, 'v20 sequential labels'
 result['view_labels']=[item[1]for item in labels]
 for tail in result['pin_tails']:
  _v14_tail(tail);sha=_v20_tail_digest(result,tail)
  if len(tail)==3 and type(tail[2])is list:
   archive=tail[2]
   assert len(archive)==2 and type(archive[0])is int and 0<=archive[0]<len(result['archive_prefixes']) and type(archive[1])is str, 'v20 archive pair'
   if archive[1]==sha+'.txt':tail[2]=archive[0]

def encode_v20_compact_rows(logical, transport_cap=PAGE_CAP):
 restored=_encode_v19_source_fragment_refs(logical)
 result=copy.deepcopy(restored);result['schema']=V20_COMPACT_SCHEMA
 for index,value in enumerate(result['replacements']):
  if type(value)is dict and 'old519_index'in value:
   assert keys(value,('old519_index',)), 'v19 indexed old519 fields'
   items=value['old519_index'];assert type(items)is list and len(items)==4 and type(items[0])is int and 0<=items[0]<519, 'v19 indexed old519 reference'
   result['replacements'][index]=items
 _v20_compact_tables(result)
 assert len(canonical(result))<=transport_cap, 'v20 same one-page cap'
 assert canonical(expand_v20_compact_fragment_refs(result,transport_cap))==canonical(logical), 'v20 ENTIRE logical inverse'
 return result

def encode_v20_compact_inner(page, transport_cap=PAGE_CAP):
 return encode_v20_compact_rows(_encode_v15_logical_source_paths(_encode_v14_logical_pin_tails(_encode_v13_logical_digest_table(page))),transport_cap)

def _v20_successor(page, transport_cap=PAGE_CAP):
 assert len(canonical(page)) <= transport_cap, 'v19 same one-page cap'
 assert keys(page, ('schema','compiled_successor','page')) and page['schema']==V20_SCHEMA, 'v19 envelope'
 inner=page['page']
 assert type(inner) is dict and inner.get('schema')==V20_COMPACT_SCHEMA, 'v19 complete v18 page'
 _v20_preflight(inner,SOURCE_CAP,transport_cap)
 entry=page['compiled_successor']
 if type(entry)is list:
  assert len(entry)==7 and entry[0]=='m', 'v19 compact singleton'
  for index in (1,3,5):assert type(entry[index])is str and re.fullmatch('[0-9a-f]{64}',entry[index]), 'v19 compact digest'
  for index in (2,4,6):assert type(entry[index])is int, 'v19 compact integer'
  for index in (2,4):assert 0<=entry[index]<=SOURCE_CAP, 'v19 compact length'
  assert 2<=entry[6]<=SOURCE_CAP and entry[6]+len(_V19_DECLARATION.encode())<=entry[4], 'v19 compact declaration bound'
  entry={'source':_V19_SOURCE,'prior_row_sha256':entry[1],
         'current':{'length':entry[2],'sha256':entry[3],'archive':'e/'+entry[3]},
         'registration':{'owner':_V19_OWNER,'current':{'length':entry[4],'sha256':entry[5],'archive':'e/'+entry[5]},'start':entry[6],'text':_V19_DECLARATION}}
 return _v19_descriptor(entry)

def authenticate_v20_registration(overlay,page,transport_cap=PAGE_CAP):
 entry=_v20_successor(page,transport_cap);registration=entry['registration']
 assert callable(overlay.compiled_current), 'v19 trusted registration binding required'
 for source,current in ((entry['source'],entry['current']),(registration['owner'],registration['current'])):
  expected=overlay.compiled_current(source)
  assert keys(expected,('length','sha256')) and expected=={key:current[key]for key in('length','sha256')}, 'v19 stale trusted current binding'
 source=overlay.current({'source':entry['source'],'compiled':True,'current':entry['current'],'views':[]})
 owner=overlay.current({'source':registration['owner'],'compiled':True,'current':registration['current'],'views':[]})
 assert type(owner) is bytes and type(source) is bytes, 'v19 ordinary current bytes'
 literal=registration['text'].encode();start=registration['start']
 assert owner.count(literal)==1 and owner[start:start+len(literal)]==literal, 'v19 actual declaration span'
 # The exact two-line declaration must begin after a blank line. An adjacent
 # cfg/test attribute or a declaration embedded in another line cannot qualify.
 assert owner[start-2:start]==b'\n\n', 'v19 declaration attribute boundary'
 return entry

def compose_v20(before,policy,page,transport_cap=PAGE_CAP):
 entry=_v20_successor(page,transport_cap)
 assert keys(policy, ('schema','page','predecessor','replacements','additions','new_fragment_edges')), 'v19 policy fields'
 assert policy['schema']=='semaprax.finite-source-overlay-policy.v2', 'v19 policy schema'
 assert policy['replacements'].count(entry['source'])==1, 'v19 explicit replacement'
 assert page['page'].get('predecessor')==policy['predecessor'], 'v19 original predecessor'
 assert H(canonical(before))==policy['predecessor']['logical_sha256'], 'v19 original base digest'
 assert before['source_cap']==SOURCE_CAP and len(before['rows'])==policy['predecessor']['rows']==519, 'v19 original base shape'
 assert before['rows'][_V19_INDEX]['source']==entry['source'], 'v19 original source position'
 original=before['rows'][_V19_INDEX]
 assert original['compiled'] is False and H(canonical(original))==entry['prior_row_sha256'], 'v19 entire old false row'
 derived=copy.deepcopy(before);derived['rows'][_V19_INDEX]['compiled']=True
 inverse=copy.deepcopy(derived);inverse['rows'][_V19_INDEX]['compiled']=False
 assert canonical(inverse)==canonical(before), 'v19 ENTIRE original base inverse'
 adjusted_policy=copy.deepcopy(policy);adjusted_page=copy.deepcopy(page['page'])
 adjusted_policy['predecessor']['logical_sha256']=H(canonical(derived))
 adjusted_page['predecessor']=copy.deepcopy(adjusted_policy['predecessor'])
 if adjusted_page['schema']==V20_COMPACT_SCHEMA:
  adjusted_page=_expand_v12_logical_view_labels(_expand_v13_logical_digest_table(_expand_v14_logical_pin_tails(_expand_v15_logical_source_paths(expand_v20_compact_fragment_refs(adjusted_page,transport_cap)))))
 # The old decoder still owns every view, unknown-field, order, fragment,
 # whole-row inverse and cap check. The derived base is never physical history.
 result=compose_values(derived,adjusted_policy,adjusted_page)
 rows={row['source']:row for row in result['rows']}
 assert len(rows)==len(result['rows']), 'v19 canonical unique rows'
 assert rows[entry['source']]['compiled'] is True and rows[entry['source']]['current']==entry['current'], 'v19 successor current'
 owner=rows[entry['registration']['owner']]
 assert owner['compiled'] is True and owner['current']==entry['registration']['current'], 'v19 owner current'
 inverse=copy.deepcopy(result);inverse['rows']=copy.deepcopy(before['rows'])
 assert canonical(inverse)==canonical(before), 'v19 complete predecessor object inverse'
 return result

def encode_v20(page,compiled_successor,transport_cap=PAGE_CAP):
 entry=_v19_descriptor(compiled_successor);registration=entry['registration']
 assert page.get('schema')==V20_COMPACT_SCHEMA, 'v20 complete compact page'
 _v20_preflight(page,SOURCE_CAP,transport_cap)
 compact=['m',entry['prior_row_sha256'],entry['current']['length'],entry['current']['sha256'],registration['current']['length'],registration['current']['sha256'],registration['start']]
 result={'schema':V20_SCHEMA,'compiled_successor':compact,'page':copy.deepcopy(page)}
 restored=_v20_successor(result,transport_cap)
 assert canonical(result['page'])==canonical(page) and canonical(restored)==canonical(compiled_successor), 'v19 ENTIRE inputs retained'
 return result


# V21 compresses the complete canonical V20 transport. The physical page
# cap is unchanged and the decompressor has a separate finite output bound.
V21_SCHEMA = 'semaprax.finite-source-overlay-page.v21'
V22_SCHEMA = 'semaprax.finite-source-overlay-page.v22'
V23_SCHEMA = 'semaprax.finite-source-overlay-page.v23'
V24_SCHEMA = 'semaprax.finite-source-overlay-page.v24'
V25_SCHEMA = 'semaprax.finite-source-overlay-page.v25'
V26_SCHEMA = 'semaprax.finite-source-overlay-page.v26'
V27_SCHEMA = 'semaprax.finite-source-overlay-page.v27'
V28_SCHEMA = 'semaprax.finite-source-overlay-page.v28'
V29_SCHEMA = 'semaprax.finite-source-overlay-page.v29'
V30_SCHEMA = 'semaprax.finite-source-overlay-page.v30'
V31_SCHEMA = 'semaprax.finite-source-overlay-page.v31'
V32_SCHEMA = 'semaprax.finite-source-overlay-page.v32'
V33_SCHEMA = 'semaprax.finite-source-overlay-page.v33'
V34_SCHEMA = 'semaprax.finite-source-overlay-page.v34'
V35_SCHEMA = 'semaprax.finite-source-overlay-page.v35'
V36_SCHEMA = 'semaprax.finite-source-overlay-page.v36'
V37_SCHEMA = 'semaprax.finite-source-overlay-page.v37'
COMPRESSED_SCHEMAS = (V21_SCHEMA,V22_SCHEMA,V23_SCHEMA,V24_SCHEMA,V25_SCHEMA,V26_SCHEMA,V27_SCHEMA,V28_SCHEMA,V29_SCHEMA,V30_SCHEMA,V31_SCHEMA,V32_SCHEMA,V33_SCHEMA,V34_SCHEMA,V35_SCHEMA,V36_SCHEMA,V37_SCHEMA)
V21_OUTPUT_CAP = 524288

# Encode thirteen bytes in sixteen JSON-safe ASCII digits. Each shorter group
# has a distinct width and rejects values outside its original byte extent.
_BASE92_ALPHABET = bytes(byte for byte in range(33, 127) if byte not in (34, 92))
_BASE92_WIDTHS = (0, 2, 3, 4, 5, 7, 8, 9, 10, 12, 13, 14, 15, 16)

def encode_base92(raw):
 result = bytearray()
 for offset in range(0, len(raw), 13):
  block = raw[offset:offset+13]
  value = int.from_bytes(block, 'big')
  digits = bytearray(_BASE92_WIDTHS[len(block)])
  for index in reversed(range(len(digits))):
   value, digit = divmod(value, 92)
   digits[index] = _BASE92_ALPHABET[digit]
  result.extend(digits)
 return bytes(result)

def decode_base92(encoded):
 assert len(encoded) <= PAGE_CAP, 'v23 encoded bound'
 result = bytearray()
 for offset in range(0, len(encoded), 16):
  digits = encoded[offset:offset+16]
  assert len(digits) in _BASE92_WIDTHS, 'v23 canonical base92 width'
  width = _BASE92_WIDTHS.index(len(digits))
  value = 0
  for symbol in digits:
   digit = _BASE92_ALPHABET.find(symbol)
   assert digit >= 0, 'v23 canonical base92 digit'
   value = value * 92 + digit
  assert value < 1 << (width * 8), 'v23 canonical base92 extent'
  result.extend(value.to_bytes(width, 'big'))
 return bytes(result)

# V24 replaces each quoted 32-byte, unpadded base64url token with SOH,
# then appends NUL and the original digests in binary, in encounter order.
# Both markers are absent from canonical JSON. The last sextet of each
# matched token has zero padding bits, so restoring it recovers exact bytes.
_V24_DIGEST_LITERAL = re.compile(rb'"([A-Za-z0-9_-]{42}[AEIMQUYcgkosw048])"')
_V24_DIGEST_BYTES = 32
_V24_MARKER_GROWTH = 44

def _expand_v24_digest_trailer(packed, length):
 skeleton, separator, trailer = packed.partition(b'\0')
 count = skeleton.count(b'\1')
 assert separator and count and len(trailer) == count * _V24_DIGEST_BYTES, 'v24 digest trailer'
 assert len(skeleton) + count * _V24_MARKER_GROWTH == length, 'v24 reconstructed length'
 chunks = iter(skeleton.split(b'\1'))
 raw = bytearray(next(chunks))
 for offset, chunk in enumerate(chunks):
  start = offset * _V24_DIGEST_BYTES
  digest = trailer[start:start+_V24_DIGEST_BYTES]
  raw.extend(b'"' + base64.urlsafe_b64encode(digest)[:-1] + b'"')
  raw.extend(chunk)
 return bytes(raw)

def _expand_v25_references(packed, length, filenames=False):
 skeleton, separator, trailer = packed.partition(b'\0')
 count = skeleton.count(b'\1')
 refs = skeleton.count(b'\2')
 assert separator and count and len(trailer) == count * 32, 'v25 digest trailer'
 names = skeleton.count(b'\3')
 assert names if filenames else refs and not names, 'digest reference kind'
 assert len(skeleton) + 44 * count + 59 * refs + 38 * names == length, 'v25 reconstructed length'
 def expand(match):
  start = int(match[1], 16) * 32
  assert start < len(trailer), 'v25 digest index'
  if match[0][0] == 3:
   return base64.urlsafe_b64encode(trailer[start:start+32])[:-1]
  return trailer[start:start+32].hex().encode('ascii')
 restored, seen = re.subn(rb'[\x02\x03]([0-9a-f]{4})', expand, skeleton)
 assert seen == refs + names, 'v25 digest reference'
 return _expand_v24_digest_trailer(restored + separator + trailer, length)

def try_encode_v25(page, compress=None):
 return _encode_references(page, compress, V25_SCHEMA)

def try_encode_v26(page, compress=None):
 return _encode_references(page, compress, V26_SCHEMA)

# V27 references only earlier, physically present quoted source paths.
# Markers are outside JSON text. Trailer bytes are never scanned.
_V27_PATH = re.compile(rb'"src/[A-Za-z0-9_./-]{1,512}"')
_V27_TOKEN = re.compile(_V27_PATH.pattern + rb'|\x04([0-9a-f]{4})')

def try_encode_v27(page, compress=None):
 return _encode_references(page, compress, V27_SCHEMA)

def _pack_v27_paths(skeleton):
 paths = {}
 def reference(match):
  name = match[0]
  if name in paths:
   return b'\4' + b'%04x' % paths[name]
  assert len(paths) < 65536, 'v27 path count'
  paths[name] = len(paths)
  return name
 return _V27_PATH.sub(reference, skeleton)

def _expand_v27_paths(packed, length):
 skeleton, sep, trailer = packed.partition(b'\0')
 assert sep and len(packed) <= length, 'v27 path envelope'
 paths = []
 output = bytearray()
 start = count = 0
 for match in _V27_TOKEN.finditer(skeleton):
  if match[1] is None:
   assert len(paths) < 65536, 'v27 path count'
   paths.append(match[0])
   continue
  index = int(match[1], 16)
  assert index < len(paths), 'v27 path index'
  size = len(output) + match.start() - start + len(paths[index])
  assert size + len(packed) - match.end() <= length, 'v27 path expansion'
  output.extend(skeleton[start:match.start()])
  output.extend(paths[index])
  start = match.end()
  count += 1
 assert count and count == skeleton.count(b'\4'), 'v27 path reference'
 output.extend(packed[start:])
 return bytes(output)

# V28 moves three- to six-digit fields into a single decimal column
# after VT, leaving width+2 in the V27 skeleton. The first NUL still
# separates the entire textual frame from the opaque binary trailer.
_V28_FIELD = re.compile(rb'(?<=[\[,])[0-9]{3,6}(?=[\],])')

def try_encode_v28(page, compress=None):
 return _encode_references(page, compress, V28_SCHEMA)

def _pack_v28_digits(skeleton, room):
 column = bytearray()
 def move(match):
  column.extend(match[0])
  return bytes([len(match[0]) + 2])
 marked = _V28_FIELD.sub(move, skeleton)
 if not column or len(marked) + 1 + len(column) > room:
  return None
 return marked + b'\v' + column

def _expand_v28_digits(packed, length):
 assert len(packed) <= length, 'v28 packed bound'
 frame, nul, trailer = packed.partition(b'\0')
 skeleton, vt, digits = frame.partition(b'\v')
 assert nul and vt and digits.isdigit(), 'v28 decimal column'
 output = bytearray()
 start = used = 0
 for match in re.finditer(rb'[\x05-\x08]', skeleton):
  at = match.start()
  assert (0 < at < len(skeleton) - 1 and skeleton[at-1] in b'[,'
          and skeleton[at+1] in b',]'), 'v28 marker boundary'
  end = used + skeleton[at] - 2
  assert end <= len(digits), 'v28 truncated column'
  output.extend(skeleton[start:at])
  output.extend(digits[used:end])
  start, used = at + 1, end
 # Each marker consumes disjoint digits already in the bounded frame.
 # Removing VT and the markers strictly shrinks the V27 input.
 assert used == len(digits), 'v28 unused digits'
 output.extend(skeleton[start:])
 output.extend(nul)
 output.extend(trailer)
 return bytes(output)

# V29 replaces the V28 decimal column with one shortest unsigned LEB128
# per marker. Separate predictors for first and later fields of each width
# keep small label changes local. No trailer byte is a marker or a delimiter.
def try_encode_v29(page, compress=None):
 return _encode_references(page, compress, V29_SCHEMA)

def _v29_fields(frame):
 for match in re.finditer(rb'[\x05-\x08]', frame):
  at = match.start()
  assert (0 < at < len(frame) - 1 and frame[at-1] in b'[,'
          and frame[at+1] in b',]'), 'v29 marker boundary'
  yield frame[at] - 2, frame[at-1]

def _pack_v29_deltas(skeleton):
 frame, vt, digits = skeleton.partition(b'\v')
 previous = {}
 output = bytearray(frame + vt)
 used = 0
 for key in _v29_fields(frame):
  end = used + key[0]
  value = int(digits[used:end])
  delta = value - previous.get(key, 0)
  previous[key] = value
  code = 2 * delta if delta >= 0 else -2 * delta - 1
  while code >= 128:
   output.append((code & 127) | 128)
   code >>= 7
  output.append(code)
  used = end
 assert used == len(digits) and used and len(output) <= len(skeleton), 'v29 column'
 return bytes(output)

def _expand_v29_deltas(packed, length):
 assert len(packed) <= length, 'v29 packed bound'
 frame, vt, column = packed.partition(b'\v')
 assert vt and b'\0' not in frame, 'v29 frame'
 output = bytearray(frame + vt)
 previous = {}
 used = 0
 for key in _v29_fields(frame):
  code = 0
  for shift in (0, 7, 14):
   assert used < len(column), 'v29 truncated delta'
   byte = column[used]
   used += 1
   code |= (byte & 127) << shift
   if byte < 128:
    assert not shift or byte, 'v29 noncanonical delta'
    break
  else:
   raise AssertionError('v29 long delta')
  value = previous.get(key, 0) + ((code >> 1) ^ -(code & 1))
  assert 10**(key[0]-1) <= value < 10**key[0], 'v29 field width'
  previous[key] = value
  assert len(output) + key[0] + len(column) - used <= length, 'v29 expanded bound'
  output.extend(str(value).encode('ascii'))
 assert used and column[used:used+1] == b'\0', 'v29 trailer boundary'
 output.extend(column[used:])
 return bytes(output)

# V30 keeps each marker in the frame and moves its four hexadecimal
# digits into a column of little-endian u16 differences after VT. Each
# marker predicts from its own preceding ordinal, initially zero.
def try_encode_v30(page, compress=None):
 return _encode_references(page, compress, V30_SCHEMA)

def _pack_v30_ordinals(packed):
 frame, vt, tail = packed.partition(b'\v')
 previous = [0] * 5
 column = bytearray()
 def move(match):
  kind = match[0][0]
  index = int(match[1], 16)
  column.extend(((index - previous[kind]) & 65535).to_bytes(2, 'little'))
  previous[kind] = index
  return match[0][:1]
 marked = re.sub(rb'[\x02-\x04]([0-9a-f]{4})', move, frame)
 assert vt and column and len(marked) + 2 * len(column) == len(frame), 'v30 reference column'
 return marked + vt + column + tail

def _expand_v30_ordinals(packed, length):
 assert len(packed) <= length, 'v30 packed bound'
 frame, vt, tail = packed.partition(b'\v')
 size = 2 * sum(frame.count(bytes([kind])) for kind in (2, 3, 4))
 assert vt and b'\0' not in frame and 0 < size <= len(tail), 'v30 reference column'
 assert len(packed) + size <= length, 'v30 expansion bound'
 previous = [0] * 5
 output = bytearray()
 used = 0
 for byte in frame:
  output.append(byte)
  if 2 <= byte <= 4:
   delta = int.from_bytes(tail[used:used+2], 'little')
   previous[byte] = (previous[byte] + delta) & 65535
   output.extend(b'%04x' % previous[byte])
   used += 2
 assert used == size, 'v30 reference count'
 output.extend(vt)
 output.extend(tail[used:])
 return bytes(output)

# V31 groups the runs between pairs of quote bytes so names and structural
# markers compress separately. The ordinal, digit and digest tails are opaque.
def try_encode_v31(page, compress=None):
 return _encode_references(page, compress, V31_SCHEMA)

def _pack_v31_strings(packed):
 frame, vt, tail = packed.partition(b'\v')
 parts = frame.split(b'"')
 assert vt and len(parts) >= 3 and len(parts) % 2 and b'\0' not in frame, 'v31 quote pairs'
 return b'"'.join(parts[::2]) + vt + b''.join(value + b'"' for value in parts[1::2]) + tail

def _expand_v31_strings(packed, length):
 assert len(packed) <= length, 'v31 packed bound'
 frame, vt, tail = packed.partition(b'\v')
 assert vt and b'\0' not in frame and b'"' in frame, 'v31 missing markers'
 result = bytearray()
 used = start = 0
 for marker in re.finditer(b'"', frame):
  end = tail.find(b'"', used)
  assert end >= 0, 'v31 truncated column'
  value = tail[used:end+1]
  assert b'\0' not in value and vt not in value, 'v31 invalid column'
  result.extend(frame[start:marker.end()])
  result.extend(value)
  used = end + 1
  start = marker.end()
 result.extend(frame[start:])
 result.extend(vt)
 result.extend(tail[used:])
 assert len(result) == len(packed), 'v31 string column size'
 return bytes(result)

# V32 keeps the V31 frame and changes only the JSON-safe alphabet.
# 93**13 > 2**85. The leading digit counts zero bits after the last byte.
_BASE93 = b' ' + _BASE92_ALPHABET

def encode_base93(data):
 assert data, 'v32 empty stream'
 result = bytearray([_BASE93[-len(data)*8 % 85]])
 def block(value):
  digits = bytearray(13)
  for i in range(12, -1, -1):
   value, digit = divmod(value, 93)
   digits[i] = _BASE93[digit]
  result.extend(digits)
 value = bits = 0
 for byte in data:
  value = (value << 8) | byte
  bits += 8
  if bits >= 85:
   bits -= 85
   block(value >> bits)
   value &= (1 << bits) - 1
 if bits:
  block(value << (85-bits))
 return bytes(result)

def decode_base93(data):
 assert 1 < len(data) <= PAGE_CAP and (len(data)-1)%13 == 0, 'v32 block length'
 pad = _BASE93.find(data[0])
 assert 0 <= pad < 85 and ((len(data)-1)//13*85-pad)%8 == 0, 'v32 padding'
 result = bytearray()
 value = bits = 0
 for start in range(1, len(data), 13):
  block = 0
  for byte in data[start:start+13]:
   digit = _BASE93.find(byte)
   assert digit >= 0, 'v32 alphabet'
   block = block * 93 + digit
  skip = pad if start+13 == len(data) else 0
  assert block < 1<<85 and block & ((1<<skip)-1) == 0, 'v32 noncanonical block'
  value = (value << (85-skip)) | (block >> skip)
  bits += 85-skip
  while bits >= 8:
   bits -= 8
   result.append((value >> bits) & 255)
  value &= (1 << bits) - 1
 return bytes(result)

def try_encode_v32(page, compress=None):
 return _encode_references(page, compress, V32_SCHEMA)

# V33 transposes V29 delta bytes before V30 moves ordinals. For each
# decimal width, write the first bytes together, then just the second
# and third bytes required by the continuation bits. No added header.
def try_encode_v33(page, compress=None):
 return _encode_references(page, compress, V33_SCHEMA)

def _pack_v33_columns(packed):
 frame, vt, tail = packed.partition(b'\v')
 columns = [[bytearray() for _ in range(3)] for _ in range(4)]
 used = 0
 for width, _ in _v29_fields(frame):
  for part in columns[width-3]:
   assert used < len(tail), 'v33 truncated delta'
   byte = tail[used]
   used += 1
   part.append(byte)
   if byte < 128:
    break
  else:
   raise AssertionError('v33 long delta')
 assert vt and used and used == len(tail), 'v33 delta count'
 return frame + vt + b''.join(part for column in columns for part in column)

def _expand_v33_columns(packed, length):
 assert len(packed) <= length, 'v33 packed bound'
 frame, vt, tail = packed.partition(b'\v')
 assert vt and b'\0' not in frame, 'v33 frame'
 widths = bytes(width for width, _ in _v29_fields(frame))
 assert 0 < len(widths) < len(tail), 'v33 delta count'
 values = [bytearray() for _ in widths]
 used = 0
 for width in range(3, 7):
  active = [value for w, value in zip(widths, values) if w == width]
  for _ in range(3):
   assert used + len(active) < len(tail), 'v33 truncated column'
   for value in active:
    value.append(tail[used])
    used += 1
   active = [value for value in active if value[-1] >= 128]
  assert not active, 'v33 long delta'
 assert tail[used] == 0, 'v33 trailer boundary'
 return frame + vt + b''.join(values) + tail[used:]

# V34 places strings with the same preceding three structural bytes
# together. The V31 frame determines the permutation without a side table.
def try_encode_v34(page, compress=None):
 return _encode_references(page, compress, V34_SCHEMA)

def _v34_strings(packed, length, *, restore=False):
 assert len(packed) <= length, 'v34 packed bound'
 frame, vt, tail = packed.partition(b'\v')
 offsets = [m.start() for m in re.finditer(b'"', frame)]
 assert vt and b'\0' not in frame and offsets, 'v34 string frame'
 runs = tail.split(b'"', len(offsets))
 assert len(runs) == len(offsets)+1, 'v34 truncated column'
 rest = runs.pop()
 assert not any(b'\0' in s or vt in s for s in runs), 'v34 invalid column'
 order = sorted(range(len(offsets)), key=lambda i: frame[max(0,offsets[i]-3):offsets[i]])
 if restore:
  values = [None] * len(order)
  for slot, value in zip(order, runs):
   values[slot] = value
 else:
  values = [runs[i] for i in order]
 return frame + vt + b'"'.join(values) + b'"' + rest

# V35 encodes repeated ASCII words only within the grouped V34 values.
# These words and their order are part of the wire format, never retrained.
_V35_WORDS = b"""source canonical txt whole before src plan tests current metadata replay cleanup main ordinary history owner shared comparison projection workspace opt receiving graph expected paired lexical prefix merge pre cursor docs original borrowed call tail scope compact evidence links final pair local hir carriers directory overlay after identity and certified browser json stage retained pins inputs invocation expression facts complete imports incoming flat sort held reflows census view reader batch value prepared oracle ailang frontier next checkpoint funded segments callees semantic alias constructor reachable heads validation proof direct audit bdd storage format boxed custody full repair inline compile modular factored physical vera historical affine release host parent gaps arena errors typed primitives byte empty selected string merged lookup singleton signature inverse prelude capacity scratch record loaded loan""".split()

def try_encode_v35(page, compress=None):
 return _encode_references(page, compress, V35_SCHEMA)

# V36 adds two-byte tokens for common lower-case path and label words.
# Control bytes 12..15 cannot occur literally in the canonical JSON string
# column. The second byte starts at 64 so it cannot hide a delimiter.
_V36_WORDS = b"""
accba accepted account accounting acquisition active actual adbe additions admission advance
advisory agent ailangcore allocation allocator alternatives ancestor application applicators
archive argv array assets atomic audio audits auth authentication authority backend backing
baec base baseline bbca bbcfda bdada bdeb bdef behavior bformat bind binding bindings blobs
block blockers blocks body borrow borrows boundaries boundary bounded branch broker budget
build builder bulk bumps bundle bursts bytes cache caecc calculator callback callbacks caller
callers calls candidate capture carrier case cast catalog cbaed cdab cdae ceebb certificate
cfde cfgpath chain change changelog checked checker checkpoints children choices classifier
classifiers clippy clone closed closure codec coherent cold collected collection collections
combined command compaction competitive compiled compiler completed completion composer
composition computed concat concurrency conditions construct contains content context
continuation contract contracts control controller controls copy core corpus corrections cost
countdown counted counts coupled coverage crates cross crossover daea daef dafc dashboard data
deadline debits deca decabbb decimal decl declaration declared decode deedb default defaults
deferred deff dense dependency descriptor devdotbo dfcc dfdf diagnostic diagnostics digest
digests discovery dispatch division document documentation domain domains download drift
earlier early eccc edfb edfcb edge edit editor eebd effect effects emission emit entries entry
enumerated enumeration envelope epoch epochs equality equation equations error eval event
exact exclusive executable exercise exit exits expansion explicit expr extension extensions
facade facf fact failure failures fallback fanout fast faults fbeda fdefe feedback field
fields filename filenames finish finite first fitting fixed fixes fixture fixtures flag flags
float floor flow focused followup followups forecast fork formatter forward fragments frame
frames front fronts function funding fused fusion gate gates generation generic genuine
grouped groups growth guard guards guides handoff harness help helper helpers heterogeneous
hirpath hist histories identities ieee immediate impact implementation import imported
incremental independent index indexed induction inference ingress initial input insertion
insertions inspect inspection installed instance instances integration intent interactions
interface interop into intrinsic introduced invariant inventory inverses invoice invoices
isolated iterative iterator join joined joint keys label labels last latch late later laws
layout leaf lean ledger legacy length library lifetime linear link lint lints linux list
literal live loader lock locked logical loop lowering macos macros mailbox manifest markers
marks match matched matching materialize materialized mechanical media memo message metered
methods mode model modes module moved msrv name named names namespace native nativeentry
nested neutral nextbig nine nominal normalization numbers numerics objects observation
observer offset only operand operands operation operations operator option oracles order
ordered ordinal output overflow overlap owned owners ownership package packages packed packet
page pages paid pairing pairs parallel parameter parity partial pass patch path payload
payments peak peaks peers pending phase platform policy pool positive prebound predecessor
predecessors prefitting prefixes preflight prefunding premerge prepends presence preserve prev
pricing prior private probe producer producers production profile profiles profiling program
progress project projected projector proofs property protocol provider public publication
python qualification qualified qualify quality queries query queue random range ranks rattle
reachability reached reacquire reacquired reacquisition read readable readers readset ready
rebind receipt receipts receiver receivers recomposition records recovery recursive reference
references refresh refs refusal refusals regen regex region registration registry remaining
render renewal renewals reopen repairs repeat replacements report reporting request requests
required reruns reservation resident residual resolution resolve resolver resources response
restore results retain retention retrieval reuse reused review reviewed root roots route
routes rows runs runtime rust rustfmt same scalar scale scan schedule schema scopes sealed
search seed seeded segment selection selector semaprax sequence serde service services session
sessions setup shallow shape shard share shipping short signatures signing single sink site
sites size sizing skeleton skill slice slices slot slots small snapshot sources split splits
stack stages stale standalone starter startup state states static status stdin steps strategy
stream streaming strict strings structural structure stub style subject subjects successor
successors support syntax table tails targets task template terminal test text thera three
through timeout total trace traces trailer trailing transfer transition transport tring tuple
type typefix types uncached unique unit unpaid unpublished unqualified unwind update useful
valid validate validator values variant vector verified verify views visit visited walk warm
wasm weighted windows wire wires witness word work worker workers workflow workflows wrappers
writer
""".split()

def try_encode_v36(page, compress=None):
 return _encode_references(page, compress, V36_SCHEMA)

# A fixed V37 dictionary. Only use it for an entire grouped string;
# all other strings retain their V36 representation.
_V37_LABELS = b"""
whole-compile35f-current-source native2858 whole-original-after-be3f28e10fc8
whole-pre-residual-layout-874a15bdd5 shared-call-inventory witness-original
declaration-abi-audit hirpath2858 shared-agent-identity-callback index-borrowed-identity
option-3819-3837 match-3837-3838 whole-original-after-85ae66ee35b3
whole-original-after-a357e24edfcb shared-retained-comparison request-schema-ownership
checked-codec-candidate-sources codec-plan-verified-ast
codec-generation-wasm-operation-ids shared-workspace-json-wasm-imports-and-cli-stdin
isolated-project-unit-fixtures nativeentry2858 program-lock-3872 locked-proof-3857
list-laws-3897 whole-12ad-current whole-dd121-current whole-ca5-repair-stage1
whole-d6f-current whole-pre-current344-f622a15bdd5 restore-warm-identity-owner
restore-complete-identity-and-frontier-owners bind-history-through-shared-harness-module
codec-test-source-history standalone-agent-identity-backing
whole-unpublished-reader-before-fast-raw-path whole-pre-projection344-reader-18fa6b5cc8
whole-pre-projection-entry-5f618547eb before-48ad8cb1a3 before-ac7916d607
workspace-inverses projection-complete-epochs-1105 projected-call-owner-facade
opt935-arm-context-custody main44-plan-frontier main44-plan-frontier-format
whole-pre-eb2-f5b1a15bdd5 whole-pre-main8a-strict-e877a6b5cc8 incoming3038
opt935-diagnostic-chain whole-before-opt785-f6-final whole-52b26-current
before-17dc620754 whole-before-ordinary-ingress-refresh whole-910-merge
completed-fork-and-live-ingress completed-fork-and-live-ingress-final
workspace-custody-da982d811 whole-pre-raw-74aba15bdd5 6184-before-raw-checkpoints
whole-before-drift-admission-1029 whole-before-custody-successors-1029
collected-ci-failures-1105 collected-ci-failures-1105-final loan-boundary-and-calls-1105
opt931-original-custody-gates opt931-closed-raw-and-label-routes premerge-f3578ff6d
projection2858 whole-original-after-1ee6c27c7e20 whole-original-after-f6687bf16ba0
whole-original-after-c93ac4c883fe whole-original-after-61c807e1dc05 recovery2858
borrowed-package-link shared-bounded-json-writer borrowed-edge-owner
exact-frontier-stages whole-merged-projection-predecessor-20261026
whole-before-alias-valid-subjects-2d2-cd403c owned-4110 pre-typefix
exact-private-constructor-stage opt903-later-validation-forecast
dependency-bumps-20261216 verify-3856 property-instances-3863 exercise-3902
locked-replay-3910 contract-faults-3906 instance-faults-3912 quality-4107 fixtures-4021
stream-record-admission application-json-wasm-host
integration-diagnostic-and-digest-reuse ci-repair-fronts-20261216 library-4007
flat-visit-qualification quality-route-signing shared-name-walk-and-render-scan
native-metered-output source-contracts-and-project-fixtures browser-calculator-fixture
whole-pre-route-census-6847a15bdd5 factored-release-oracles
declaration-tag-complete-inputs prefix-legacy-import receiving-import-cap
whole-before-focused133-test-repair-current final-account-controls
whole-5075-before-compile-repair whole-before-focused205-latch-fix
selected-path-ordinary-controls exact-borrowed-prefix-profile linear-ast-children
whole-b5a7f2ba01b2-source whole-original-after-36323cd8461c
whole-original-after-076c0150da23 loan-scopes opt892-compact-lookup-equation
runtime-fixture-receivers literal-format-counted-scan format-walk borrowed-format-text
opt892-executable-qualification opt892-neutral-sequence whole-reader-census-stage
constructor-census-785 candidate-source-type-785 checkpoint-record-identity-backing
shared-checkpoint-wire-identities typed-carrier-identities selected-root-identity
vec-source-selector invariant-identity-reuse
workspace-fixtures-candidate-field-requests-and-frame-growth
whole-pre-shared-reader-format-current whole-main28-actual-git-current
opt951-fallback-ownership opt935-source-audit-lints opt935-audit-recomposition
opt935-historical-json-loader strings3038 opt898-scratch-audit opt898-dense-abi
opt898-directory-invoice projection344-stage
whole-before-explicit-directory-imports-current opt898-census-by-mode
opt903-empty-generic-template-table opt903-format-template-census
mode-six-identity-backing projected-call-owners whole-prelude-receiving-inputs
prelude-input-before-normalization opt916-certificate-controls
mode6-historical-equations history-paired event-macros whole-required-incoming-stage
history-stages schema-source schema-tail whole-pre-v6-fixture-current pre-typed-slot
cold-formatter-matched-report-control complete-countdown-invoices
paired-tail-independent-segment-census whole-pre-expression-facts-54e85de6c0
whole-pre-main671-reader-ffa6b5cc8 694-before-compiled-remaining
0ec-before-metadata-views whole-before-cursor-registration-8524
whole-before-e177-scope-windows whole-before-physical-clone-d70e
whole-before-matching-a281 whole-before-ci-inputs-20261021
whole-before-ci-registration-inverses-20261103 whole-before-sv1 ci1105receiver
whole-910-late-lookup-and-unwind whole-910-bounded-base85-and-lookup
opt935-cross-harness-audits windows-fixed-codec-source cursor-main-final
cursor-main-cap-final cursor-shared-namespace borrowed-context-source-audit
before-selector-generation-rebind opt935-live-ancestor-census
declaration-warm-invoice-inverse declaration-copy-record-get
declaration-copy-record-fixture wasm-collection-keys-ef0e81d11 operations-replay-dec18
fields2858 sort-wire-37f5433f7 selector-presence selector-live-input
whole-next54-current whole-controller-current-before-shared-allocator
workspace-fixtures-95f1df77b semantic-fixtures-cd20ba571 shared-report-diagnostics
law-test-harness integration14 whole-pre-observer-1e-controller-current
whole-browser-owner-before-acquisition whole-accepted-current-source-before-main671
whole-boxed-receiving-classifier-current opt955-lexical-cursor-renewal
same-ledger-vector-funding opt935-overlay-predecessors cleanup2858
whole-boxed-source-4fba-current 3d81-before-boxed-source-custody validation3038
whole-v11-f149-current valid2858b replay-memo-and-receiver-source
path-join-unwind-observer whole-before-explicit-import-acquisition
opt759-complete-compact-checkpoints opt742-opt743-contract-owners-qualified
opt935-boxed-and-cursor-inputs history-fixture-producers flat-fanout-oracle
whole-before-lint-followup-current opt903-main-deferred-joint-census
share-call-classifiers flat-admission-import-order whole-910-codec-parity
reuse-function-name-walk-frames integration9 opt913-sort-match-guard
opt935-frontier-readset opt903-release-audit opt935-last-use-receiver-audit
canonical-retained-dispatch whole-main-a73-physical-source memo-storage-reacquisition
projection-and-plan-history before-next1060-current opt745-query-custody
opt937-prefix-stream-final-qualification map-reopen-borrowed byte-read-identities-63c8
opt935-frontier-custody opt931-exact-v13-python-predecessor opt935-baseline-rustfmt
whole-910-retained-joint-ingress whole-main-573-physical-source
whole-main-f96-physical-source exact-earlier-directory-pins
opt935-direct-enumeration-storage-fixture whole-immediate-before-fitting-current
whole-main-e8-physical-source whole-next-big-batch-parent-current
whole-boxed-path-catalog-current whole-before-prelude-inverse-d70e
whole-before-bundle-regen ci1106-agent-bundle before-reviewed-pr-skill-20261108
whole-910-agent-bundle opt935-agent-skill-bundle opt935-diagnostic-catalog-bundle
opt722-agent-skill-current-diagnostic-pin release014fixtures release15-digests
browser-web-ordinary-347f-format integration7 whole-main090-declared-cursor-epoch
whole-before-cfgpath-current shared-agent-carrier
whole-before-default-refusal-edb-physical-edb74d opt931-source-front-authentication
opt935-oracle-rc-tests certified-plan-countdown opt935-legacy-ci-receivers
compact-frontier-physical-input whole-cold-v2-harness-lint-scope ci-replay-checkpoints
shared-ci-replay physical-faf7de3050 workspace-ci-receipts
whole-before-first-logical-audit before-first-logical-audit stale-projection-pins
neutral-branch-selection opt745-opt778-qualification opt796-split-cache-controls
single-package-wire-owners opt935-invocation-audits opt738-byte-helper-index
status-replay-reservation-850 metadata-and-platform-guards opt932-borrowed-row-receiving
borrowed-canonical-loan-receiver-20261116 opt932-streaming-caller-qualification
opt932-independent-terminal-walk ci-reader-repair merge-main-history-4203
whole-910-unwind-control ordinary-var-root-forecast compact-digest-single-pass
physical-2f5a463050 digest-trailer-transport filenames26 opt903-closed-roots-gate
mode-six-preflight-scratch physical-064f545f23 before-main-borrowed1033-current
opt940-merged-projection-final opt940-complete-cost-cursor opt935-audit-receipts
opt935-diagnostic-owners mode6-constructor-entry provider-cost-history
opt935-constructor-inverse report-ingress-root-rebind-20261115
opt935-projection-shard-source-bindings report947-ci
shared-wasm-import-counts-and-source-readers diagnostic-offset-dec18
complete-value-owner-824-stage shared-vector-operands complete-retained847-owner
complete-retained847-entry complete-owned-growth-cursor complete-independent-receiver
physical-35e0b3d7eb physical-48ad8cb1a3 merged-current-qualification
merged-current-named-qualification
refresh-current-merged-projection-and-retain-whole-prior merged-projection-current
shared-sort-census shared-descriptor-replay borrow-descriptor-rows borrow-string-slots
vera-test-predecessor status-replay-inverse-850 filename_tests opt935-f247-live-replay
constructor-903-history opt937-borrowed-prefix-stream project-exact-core-budget
before-branch-frame-inverse-rebind whole-introduced-allocation-c22
cfg-snapshot-and-cursor-fixtures whole-before-clippy-recovery prelude-contract
ordered-workspace-prelude fmt-successor-fronts constructor-903-controls workspace2858
prelude2858 registry3038 map-reopen-shape
""".split()

def try_encode_v37(page, compress=None):
 return _encode_references(page, compress, V37_SCHEMA)

def _v35_words(packed, length, *, restore=False, extended=False, labels=False):
 assert len(packed) <= length, 'v35 packed bound'
 frame, vt, tail = packed.partition(b'\v')
 count = frame.count(b'"')
 assert vt and b'\0' not in frame and count, 'v35 string frame'
 runs = tail.split(b'"', count)
 assert len(runs) == count+1, 'v35 truncated column'
 rest = runs.pop()
 column = b'"'.join(runs)+b'"'
 assert b'\0' not in column and vt not in column, 'v35 invalid column'
 limit = length - len(frame) - 1 - len(rest)
 if restore:
  values = bytearray()
  stream = iter(column)
  for token in stream:
   if labels and token in (16,17):
    digit = next(stream, -1)
    index = (token-16)*192 + digit-64
    assert digit >= 64 and index < len(_V37_LABELS), 'v37 invalid label'
    word = _V37_LABELS[index]
   elif extended and 12 <= token <= 15:
    digit = next(stream, -1)
    index = (token-12)*192 + digit-64
    assert digit >= 64 and index < len(_V36_WORDS), 'v36 invalid word'
    word = _V36_WORDS[index]
   elif token == 255:
    token = next(stream, -1)
    assert token >= 128, 'v35 invalid literal'
    word = bytes([token])
   else:
    word = _V35_WORDS[token-128] if token >= 128 else bytes([token])
   assert len(values)+len(word) <= limit, 'v35 output bound'
   values.extend(word)
 else:
  table = {word:bytes([128+i]) for i,word in enumerate(_V35_WORDS)}
  if extended:
   assert not re.search(rb'[\x0c-\x0f]',column), 'v36 reserved byte'
   table.update({word:bytes([12+i//192,64+i%192]) for i,word in enumerate(_V36_WORDS)})
  def encode(match):
   word = match[0]
   return b'\xff'+word if word[0] >= 128 else table.get(word, word)
  def pack(data):
   return re.sub(rb'[a-z]+|[\x80-\xff]', encode, data)
  if labels:
   assert not re.search(rb'[\x10\x11]',column), 'v37 reserved byte'
   tokens = {word:bytes([16+i//192,64+i%192]) for i,word in enumerate(_V37_LABELS)}
   values = b''.join((tokens.get(run) or pack(run))+b'"' for run in runs)
  else:
   values = pack(column)
  assert len(values) <= limit, 'v35 encoded bound'
 return frame+vt+values+rest

def _encode_references(page, compress, schema):
 wire_schema = schema
 if schema in (V32_SCHEMA,V33_SCHEMA,V34_SCHEMA,V35_SCHEMA,V36_SCHEMA,V37_SCHEMA):
  schema = V31_SCHEMA
 import zlib
 assert page.get('schema') == V20_SCHEMA, 'v25 complete v20 page'
 raw = canonical(page)
 assert len(raw) <= V21_OUTPUT_CAP, 'v25 output bound'
 trailer = bytearray()
 indices = {}
 def digest_slot(match):
  digest = base64.urlsafe_b64decode(match[1] + b'=')
  indices.setdefault(digest.hex().encode('ascii'), len(trailer) // 32)
  trailer.extend(digest)
  return b'\1'
 skeleton = _V24_DIGEST_LITERAL.sub(digest_slot, raw)
 def reference(match):
  index = indices.get(match[0])
  if index is None or index > 65535:
   return match[0]
  return b'\2' + f'{index:04x}'.encode('ascii')
 skeleton = re.sub(rb'[0-9a-f]{64}', reference, skeleton)
 if schema in (V26_SCHEMA,V27_SCHEMA,V28_SCHEMA,V29_SCHEMA,V30_SCHEMA,V31_SCHEMA):
  def filename(match):
   digest = base64.urlsafe_b64decode(match[0] + b'=')
   index = indices.get(digest.hex().encode('ascii'))
   if index is None or index > 65535:
    return match[0]
   return b'\3' + f'{index:04x}'.encode('ascii')
  skeleton = re.sub(rb'[A-Za-z0-9_-]{42}[AEIMQUYcgkosw048](?=\.txt)', filename, skeleton)
  if b'\3' not in skeleton:
   return None
  if schema in (V27_SCHEMA,V28_SCHEMA,V29_SCHEMA,V30_SCHEMA,V31_SCHEMA):
   skeleton = _pack_v27_paths(skeleton)
   if b'\4' not in skeleton:
    return None
   if schema in (V28_SCHEMA,V29_SCHEMA,V30_SCHEMA,V31_SCHEMA):
    skeleton = _pack_v28_digits(skeleton, len(raw) - 1 - len(trailer))
    if skeleton is None:
     return None
    if schema in (V29_SCHEMA,V30_SCHEMA,V31_SCHEMA):
     skeleton = _pack_v29_deltas(skeleton)
     if wire_schema in (V33_SCHEMA,V34_SCHEMA,V35_SCHEMA,V36_SCHEMA,V37_SCHEMA):
      skeleton = _pack_v33_columns(skeleton)
    if schema in (V30_SCHEMA,V31_SCHEMA):
     skeleton = _pack_v30_ordinals(skeleton)
     if schema == V31_SCHEMA:
      skeleton = _pack_v31_strings(skeleton)
      if wire_schema in (V34_SCHEMA,V35_SCHEMA,V36_SCHEMA,V37_SCHEMA):
       skeleton = _v34_strings(skeleton, len(raw))
       if wire_schema in (V35_SCHEMA,V36_SCHEMA,V37_SCHEMA):
        skeleton = _v35_words(skeleton, len(raw)-1-len(trailer), extended=wire_schema in (V36_SCHEMA,V37_SCHEMA), labels=wire_schema==V37_SCHEMA)
 elif b'\2' not in skeleton:
  return None
 if compress is None:
  writer = zlib.compressobj(9, zlib.DEFLATED, zlib.MAX_WBITS, 7)
  compressed = (writer.compress(skeleton + b'\0') + writer.flush(zlib.Z_BLOCK)
                + writer.compress(trailer) + writer.flush())
 else:
  compressed = compress(skeleton + b'\0' + trailer)
 encode = encode_base93 if wire_schema in (V32_SCHEMA,V33_SCHEMA,V34_SCHEMA,V35_SCHEMA,V36_SCHEMA,V37_SCHEMA) else encode_base92
 wire = dict(schema=wire_schema, length=len(raw), sha256=H(raw),
             payload=encode(compressed).decode('ascii'))
 if len(canonical(wire)) > PAGE_CAP:
  return None
 assert expand_compressed_page(wire) == page, 'ENTIRE compressed v25 inverse'
 return wire

def expand_compressed_page(page):
 import zlib
 assert keys(page, ('schema','length','sha256','payload')) and page['schema'] in COMPRESSED_SCHEMAS, 'compressed closed envelope'
 assert len(canonical(page))<=PAGE_CAP, 'v21 same one-page cap'
 length=page['length']
 assert type(length) is int and 0<length<=V21_OUTPUT_CAP, 'v21 output bound'
 encoded=page['payload']
 columns=page['schema'] in (V33_SCHEMA,V34_SCHEMA,V35_SCHEMA,V36_SCHEMA,V37_SCHEMA)
 labels=page['schema']==V37_SCHEMA
 extended=labels or page['schema']==V36_SCHEMA
 dictionary=extended or page['schema']==V35_SCHEMA
 grouped=page['schema'] in (V34_SCHEMA,V35_SCHEMA,V36_SCHEMA,V37_SCHEMA)
 assert type(encoded) is str, 'v21 payload type'
 if page['schema']==V21_SCHEMA:
  compressed=base64.b64decode(encoded,validate=True)
  assert base64.b64encode(compressed).decode()==encoded, 'v21 canonical base64'
 elif page['schema']==V22_SCHEMA:
  compressed=base64.b85decode(encoded)
  assert base64.b85encode(compressed).decode()==encoded, 'v22 canonical base85'
 elif page['schema'] in (V32_SCHEMA,V33_SCHEMA,V34_SCHEMA,V35_SCHEMA,V36_SCHEMA,V37_SCHEMA):
  compressed=decode_base93(encoded.encode('utf-8'))
  page=dict(page,schema=V31_SCHEMA)
 else:
  compressed=decode_base92(encoded.encode('utf-8'))
 stream=zlib.decompressobj()
 raw=stream.decompress(compressed,length if page['schema'] in (V28_SCHEMA,V29_SCHEMA,V30_SCHEMA,V31_SCHEMA) else length+1)
 assert stream.eof and not stream.unused_data and not stream.unconsumed_tail, 'v21 complete single stream'
 if page['schema']==V31_SCHEMA:
  if dictionary:
   raw=_v35_words(raw,length,restore=True,extended=extended,labels=labels)
  if grouped:
   raw=_v34_strings(raw,length,restore=True)
  raw=_expand_v31_strings(raw,length)
 if page['schema'] in (V30_SCHEMA,V31_SCHEMA):
  raw=_expand_v30_ordinals(raw,length)
 if columns:
  raw=_expand_v33_columns(raw,length)
 if page['schema'] in (V29_SCHEMA,V30_SCHEMA,V31_SCHEMA):
  raw=_expand_v29_deltas(raw,length)
 if page['schema'] in (V28_SCHEMA,V29_SCHEMA,V30_SCHEMA,V31_SCHEMA):
  raw=_expand_v28_digits(raw,length)
 if page['schema'] in (V27_SCHEMA,V28_SCHEMA,V29_SCHEMA,V30_SCHEMA,V31_SCHEMA):
  raw=_expand_v27_paths(raw,length)
 if page['schema'] in (V25_SCHEMA,V26_SCHEMA,V27_SCHEMA,V28_SCHEMA,V29_SCHEMA,V30_SCHEMA,V31_SCHEMA):
  raw=_expand_v25_references(raw,length,page['schema']!=V25_SCHEMA)
 elif page['schema']==V24_SCHEMA:
  raw=_expand_v24_digest_trailer(raw,length)
 assert len(raw)==length and H(raw)==page['sha256'], 'v21 complete logical bytes'
 value=parse(raw)
 assert value.get('schema')==V20_SCHEMA, 'v21 complete v20 page'
 return value

def try_encode_v24(page):
 import zlib
 assert page.get('schema') == V20_SCHEMA, 'v24 complete v20 page'
 raw = canonical(page)
 assert len(raw) <= V21_OUTPUT_CAP, 'v24 output bound'
 trailer = bytearray()
 def replace_digest(match):
  trailer.extend(base64.urlsafe_b64decode(match[1] + b'='))
  return b'\1'
 skeleton = _V24_DIGEST_LITERAL.sub(replace_digest, raw)
 if not trailer:
  return None
 compressor = zlib.compressobj(9, zlib.DEFLATED, zlib.MAX_WBITS, 7)
 compressed = (compressor.compress(skeleton + b'\0') + compressor.flush(zlib.Z_BLOCK)
               + compressor.compress(trailer) + compressor.flush())
 result = dict(schema=V24_SCHEMA, length=len(raw), sha256=H(raw),
               payload=encode_base92(compressed).decode('ascii'))
 if len(canonical(result)) > PAGE_CAP:
  return None
 assert expand_compressed_page(result) == page, 'ENTIRE compressed v20 inverse'
 return result

def encode_compressed_page(page,schema=V22_SCHEMA):
 import zlib
 if schema==V37_SCHEMA:
  result=try_encode_v37(page)
  assert result is not None, 'v37 missing fields or exceeds the page bounds'
  return result
 if schema==V36_SCHEMA:
  result=try_encode_v36(page)
  assert result is not None, 'v36 missing fields or exceeds the page bounds'
  return result
 if schema==V35_SCHEMA:
  result=try_encode_v35(page)
  assert result is not None, 'v35 missing fields or exceeds the page bounds'
  return result
 if schema==V34_SCHEMA:
  result=try_encode_v34(page)
  assert result is not None, 'v34 missing fields or exceeds the page bounds'
  return result
 if schema==V33_SCHEMA:
  result=try_encode_v33(page)
  assert result is not None, 'v33 missing fields or exceeds the page bounds'
  return result
 if schema==V32_SCHEMA:
  result=try_encode_v32(page)
  assert result is not None, 'v32 missing fields or exceeds the page bounds'
  return result
 if schema==V31_SCHEMA:
  result=try_encode_v31(page)
  assert result is not None, 'v31 missing fields or exceeds the page bounds'
  return result
 if schema==V30_SCHEMA:
  result=try_encode_v30(page)
  assert result is not None, 'v30 missing references, digits or exceeds the page bounds'
  return result
 if schema==V29_SCHEMA:
  result=try_encode_v29(page)
  assert result is not None, 'v29 missing references, digits or exceeds the page bounds'
  return result
 if schema==V28_SCHEMA:
  result=try_encode_v28(page)
  assert result is not None, 'v28 missing references, digits or exceeds the page bounds'
  return result
 if schema==V27_SCHEMA:
  result=try_encode_v27(page)
  assert result is not None, 'v27 missing references or exceeds the one-page cap'
  return result
 if schema==V26_SCHEMA:
  result=try_encode_v26(page)
  assert result is not None, 'v26 no filename references or exceeds the one-page cap'
  return result
 if schema==V25_SCHEMA:
  result=try_encode_v25(page)
  assert result is not None, 'v25 no references or exceeds the one-page cap'
  return result
 if schema==V24_SCHEMA:
  result=try_encode_v24(page)
  assert result is not None, 'v24 no digest trailer or exceeds the one-page cap'
  return result
 assert page.get('schema')==V20_SCHEMA, 'v21 complete v20 page'
 raw=canonical(page)
 assert len(raw)<=V21_OUTPUT_CAP, 'v21 output bound'
 assert schema in COMPRESSED_SCHEMAS, 'closed compression schema'
 encode={V21_SCHEMA:base64.b64encode,V22_SCHEMA:base64.b85encode,V23_SCHEMA:encode_base92}[schema]
 def envelope(compressed):
  return dict(schema=schema,length=len(raw),sha256=H(raw),
              payload=encode(compressed).decode())
 result=envelope(zlib.compress(raw,9))
 if len(canonical(result))>PAGE_CAP:
  # Keep the original encoding for pages that already fit. Tune the
  # compressor's bounded working memory for larger inputs.
  compressor=zlib.compressobj(9,zlib.DEFLATED,zlib.MAX_WBITS,7)
  result=envelope(compressor.compress(raw)+compressor.flush())
 if len(canonical(result))>PAGE_CAP:
  # A block boundary can improve the Huffman tables while retaining the
  # same single stream, sliding window, and decoded byte limit.
  for boundary in range(45_000,len(raw),10_000):
   compressor=zlib.compressobj(9,zlib.DEFLATED,zlib.MAX_WBITS,7)
   compressed=(compressor.compress(raw[:boundary])+compressor.flush(zlib.Z_BLOCK)
               +compressor.compress(raw[boundary:])+compressor.flush())
   candidate=envelope(compressed)
   if len(canonical(candidate))<=PAGE_CAP:
    result=candidate
    break
 if len(canonical(result))>PAGE_CAP:
  # Preserve one stream and the same limits when the full catalog needs
  # additional Huffman block boundaries.
  cuts = (1690, 23170, 45740, 49325, 67600, 91655, 107540, 128930, 130570, 137260, 151540, 171540, 177930, 181595, 189445, 194150, 201920, 221150, 230845, 233465, 247120, 255865, 283815, 284115, 291345, 291635, 320545, 330985, 345230, 365465, 373990, 395265, 410710)
  compressor=zlib.compressobj(9,zlib.DEFLATED,zlib.MAX_WBITS,8)
  chunks=[]; previous=0
  for cut in cuts:
   if cut>=len(raw):break
   chunks.extend((compressor.compress(raw[previous:cut]),compressor.flush(zlib.Z_BLOCK)))
   previous=cut
  chunks.extend((compressor.compress(raw[previous:]),compressor.flush()))
  result=envelope(b''.join(chunks))
 assert expand_compressed_page(result)==page, 'ENTIRE compressed v20 inverse'
 return result

# Main also published two named-view envelopes under V12 and V13. Select
# them only by their disjoint closed envelope and use the sealed full decoder.
def compose_named_view_page(before,policy,page):
 from pathlib import Path
 sha='77da677a72ec0275167bf0ecc7696e1482c9afd15da4212d5fcfe02e64f95b03'
 length=65063
 path=Path(__file__).resolve().parents[3]/'e'/sha
 raw=_read_fixed_source(path,length)
 assert len(raw)==length and H(raw)==sha, 'named codec fixed bytes'
 namespace={}
 exec(compile(raw,str(path),'exec'),namespace)
 return namespace['compose_values'](before,policy,page)

def v9_pin(value, named, encode=False):
 # Documented slots only; extra fields retain object form.
 if encode:
  expected=('name','length','sha256','archive') if named else ('length','sha256','archive')
  if not keys(value,expected):return copy.deepcopy(value)
  pin(value)
  if named and type(value['name']) is not str:return copy.deepcopy(value)
  result=([value['name']] if named else [])+[value['length'],value['sha256']]
  if value['archive']!='e/'+value['sha256']:result.append(value['archive'])
  return result
 if type(value) is not list:return copy.deepcopy(value)
 count=3 if named else 2
 assert len(value) in (count,count+1), 'v9 pin arity'
 offset=1 if named else 0
 if named:assert type(value[0]) is str, 'v9 view name'
 length,sha=value[offset:offset+2]
 assert type(sha) is str, 'v9 digest type'
 result=dict(length=length,sha256=sha,archive=value[-1] if len(value)==count+1 else 'e/'+sha)
 if named:result['name']=value[0]
 pin(result)
 return result

def transform_v9_pin_slots(page, encode=False):
 # One row and one fragment; no recursive matching.
 result=copy.deepcopy(page)
 def row_pins(row):
  assert type(row) is dict, 'v9 literal row'
  if 'current' in row:row['current']=v9_pin(row['current'],False,encode)
  if 'views' in row:
   assert type(row['views']) is list, 'v9 views'
   row['views']=[v9_pin(view,True,encode) for view in row['views']]
 def fragment_pins(fragments):
  if fragments is None:return
  assert type(fragments) is list, 'v9 fragments'
  for fragment in fragments:
   assert type(fragment) is dict, 'v9 fragment row'
   if 'canonical_source' not in fragment:row_pins(fragment)
 for group in ('replacements','additions'):
  assert type(result[group]) is list, 'v9 rows'
  for row in result[group]:
   assert type(row) is dict, 'v9 row'
   if 'old519_index' in row:
    assert group=='replacements' and keys(row,('old519_index',)), 'v9 indexed row'
    reference=row['old519_index']
    assert type(reference) is list and len(reference)==4, 'v9 old519 arity'
    reference[1]=v9_pin(reference[1],False,encode)
    assert type(reference[2]) is list, 'v9 appended views'
    reference[2]=[v9_pin(view,True,encode) for view in reference[2]]
    fragment_pins(reference[3])
   else:
    row_pins(row)
    if 'fragments' in row:fragment_pins(row['fragments'])
 return result

def expand_v9_pins(page):
 assert page['schema']==V9_SCHEMA
 result=transform_v9_pin_slots(page);result['schema']=V8_SCHEMA
 return result

def encode_v9_pins(page):
 assert page['schema']==V8_SCHEMA
 result=transform_v9_pin_slots(page,True);result['schema']=V9_SCHEMA
 assert canonical(expand_v9_pins(result))==canonical(page), 'v9 ENTIRE V8 page inverse'
 assert len(canonical(result))<=PAGE_CAP, 'v9 same one-page cap'
 return result

def v10_base(before,policy):
 assert len(before['rows'])==519 and type(policy['predecessor']['rows']) is int and policy['predecessor']['rows']==519, 'v10 old rows'
 assert type(before['source_cap']) is int and before['source_cap']==SOURCE_CAP, 'v10 source cap'
 assert H(canonical(before))==policy['predecessor']['logical_sha256'], 'v10 authenticated old519'


def v10_pin(value,named,before,encode=False):
 if type(value) is not list:return copy.deepcopy(value)
 if encode:
  expanded=v9_pin(value,named)
  if v9_pin(expanded,named,True)!=value:return copy.deepcopy(value)
  name=expanded.pop('name') if named else None
  index=next((i for i,row in enumerate(before['rows']) if row['current']==expanded),None)
  return copy.deepcopy(value) if index is None else ([name,index] if named else [index])
 offset=int(named)
 if len(value)!=offset+1:return copy.deepcopy(value)
 if named:assert type(value[0]) is str, 'v10 view name'
 index=value[offset];assert type(index) is int and 0<=index<519, 'v10 pin index'
 current=copy.deepcopy(before['rows'][index]['current']);assert keys(current,('length','sha256','archive')), 'v10 exact current pin'
 pin(current)
 if named:current['name']=value[0]
 return v9_pin(current,named,True)


def transform_v10_pin_slots(page, before, policy, encode=False):
 v10_base(before,policy)
 def convert(value,named,encode=False):return v10_pin(value,named,before,encode)
 # One row and one fragment; no recursive matching.
 result=copy.deepcopy(page)
 def row_pins(row):
  assert type(row) is dict, 'v9 literal row'
  if 'current' in row:row['current']=convert(row['current'],False,encode)
  if 'views' in row:
   assert type(row['views']) is list, 'v9 views'
   row['views']=[convert(view,True,encode) for view in row['views']]
 def fragment_pins(fragments):
  if fragments is None:return
  assert type(fragments) is list, 'v9 fragments'
  for fragment in fragments:
   assert type(fragment) is dict, 'v9 fragment row'
   if 'canonical_source' not in fragment:row_pins(fragment)
 for group in ('replacements','additions'):
  assert type(result[group]) is list, 'v9 rows'
  for row in result[group]:
   assert type(row) is dict, 'v9 row'
   if 'old519_index' in row:
    assert group=='replacements' and keys(row,('old519_index',)), 'v9 indexed row'
    reference=row['old519_index']
    assert type(reference) is list and len(reference)==4, 'v9 old519 arity'
    reference[1]=convert(reference[1],False,encode)
    assert type(reference[2]) is list, 'v9 appended views'
    reference[2]=[convert(view,True,encode) for view in reference[2]]
    fragment_pins(reference[3])
   else:
    row_pins(row)
    if 'fragments' in row:fragment_pins(row['fragments'])
 return result


def expand_v10_pins(before,policy,page):
 assert page['schema']==V10_SCHEMA
 result=transform_v10_pin_slots(page,before,policy);result['schema']=V9_SCHEMA
 return result


def encode_v10_pins(before,policy,page):
 assert page['schema']==V9_SCHEMA
 result=transform_v10_pin_slots(page,before,policy,True);result['schema']=V10_SCHEMA
 assert canonical(expand_v10_pins(before,policy,result))==canonical(page), 'v10 ENTIRE V9 page inverse'
 assert len(canonical(result))<=PAGE_CAP, 'v10 same one-page cap'
 return result
