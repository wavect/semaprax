//! Copy-record vectors reuse one authenticated scalar-word allocation.
pub(super) fn emit_runtime(output: &mut impl super::super::COutput, keys: bool) {
    output.push_str(super::ROW_SORT);
    output.push_str(RUNTIME);
    if keys {
        output.push_str(include_str!("sort_keys.c"));
    }
}
const RUNTIME: &str = r#"
static __attribute__((unused, always_inline)) inline struct spx_vec_authority_entry *spx_copy_vec_check(struct spx_context *c, const spx_vec_v1 *s, uint64_t width) {
    struct spx_vec_authority_entry *e = spx_vec_require_valid(c,s,UINT32_C(1));
    if(width==UINT64_C(0)||width>UINT64_C(8)||s->len%width||s->capacity%width)spx_runtime_invariant_failure("invalid Copy record Vec stride");
    return e;
}
static __attribute__((unused, always_inline)) inline void spx_copy_vec_commit(struct spx_context *c, spx_vec_v1 *s, struct spx_vec_authority_entry *e, spx_vec_v1 *r) {
    if(r==NULL||r==s)spx_runtime_invariant_failure("invalid Copy record Vec result");
    s->generation=spx_vec_next_generation(c);e->generation=s->generation;e->len=s->len;
    r->ptr=s->ptr;r->len=s->len;r->capacity=s->capacity;r->generation=s->generation;r->type_tag=s->type_tag;r->authority=s->authority;*s=(spx_vec_v1){0};
}
static __attribute__((unused)) spx_status_token spx_copy_vec_new(struct spx_context*c,uint64_t width,uint64_t n,spx_vec_v1*r) {
    if(width==UINT64_C(0)||width>UINT64_C(8))spx_runtime_invariant_failure("invalid Copy record Vec width");
    if(n>SPX_VEC_MAX_CAPACITY/width)return spx_vec_failure(c,UINT32_C(3));
    return spx_vec_with_capacity(c,UINT32_C(1),n*width,r);
}
static __attribute__((unused, always_inline)) inline spx_status_token spx_copy_vec_push(struct spx_context*c,spx_vec_v1*s,uint64_t width,const uint64_t*words,spx_vec_v1*r) {
    struct spx_vec_authority_entry*e=spx_copy_vec_check(c,s,width);
    if(s->len==s->capacity)return spx_vec_failure(c,UINT32_C(1));
    uint64_t*v=(uint64_t*)(void*)s->ptr;
    for(uint64_t k=0;k<width;++k)v[s->len+k]=words[k];
    s->len+=width;spx_copy_vec_commit(c,s,e,r);return SPX_STATUS_SUCCESS;
}
static __attribute__((unused, always_inline)) inline spx_status_token spx_copy_vec_set(struct spx_context*c,spx_vec_v1*s,uint64_t width,uint64_t i,const uint64_t*words,spx_vec_v1*r) {
    struct spx_vec_authority_entry*e=spx_copy_vec_check(c,s,width);
    if(i>=s->len/width)return spx_vec_failure(c,UINT32_C(2));
    uint64_t*v=(uint64_t*)(void*)s->ptr;
    for(uint64_t k=0;k<width;++k)v[i*width+k]=words[k];
    spx_copy_vec_commit(c,s,e,r);return SPX_STATUS_SUCCESS;
}
static __attribute__((unused)) uint64_t spx_copy_vec_key(uint32_t tag,uint64_t b) {
    if(tag==UINT32_C(1))return b^UINT64_C(0x8000000000000000);
    if(tag==UINT32_C(2))return (b&UINT64_C(0xffffffff))^UINT64_C(0x80000000);
    if(tag==UINT32_C(6)){b&=UINT64_C(0xffffffff);return (b&UINT64_C(0x80000000))?(~b&UINT64_C(0xffffffff)):(b^UINT64_C(0x80000000));}
    if(tag==UINT32_C(7))return (b&UINT64_C(0x8000000000000000))?~b:(b^UINT64_C(0x8000000000000000));
    return b;
}
typedef struct{uint32_t width;const uint32_t*tags;}spx_copy_row_order_v1;
static __attribute__((unused)) int spx_copy_row_compare_v1(const void*x,const unsigned char*a,const unsigned char*b) {
    const spx_copy_row_order_v1*o=x;
    for(uint32_t k=0;k<o->width;++k){
        uint64_t p,q;memcpy(&p,a+k*sizeof(p),sizeof(p));memcpy(&q,b+k*sizeof(q),sizeof(q));
        p=spx_copy_vec_key(o->tags[k],p);q=spx_copy_vec_key(o->tags[k],q);
        if(p!=q)return p>q?1:-1;
    }
    return 0;
}
static __attribute__((unused)) spx_status_token spx_copy_vec_sort(struct spx_context*c,spx_vec_v1*s,uint64_t width,const uint32_t*tags,spx_vec_v1*r) {
    struct spx_vec_authority_entry*e=spx_copy_vec_check(c,s,width);
    spx_copy_row_order_v1 order={(uint32_t)width,tags};
    spx_vec_sort_rows_v1((unsigned char*)(void*)s->ptr,s->len/width,(size_t)width*sizeof(uint64_t),&order,spx_copy_row_compare_v1);
    spx_copy_vec_commit(c,s,e,r);return SPX_STATUS_SUCCESS;
}
"#;
