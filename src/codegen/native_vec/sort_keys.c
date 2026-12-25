typedef struct{const uint32_t*tags;uint32_t count;const uint32_t*keys;const uint32_t*descending;}spx_copy_keys_order_v1;
static __attribute__((unused)) int spx_copy_keys_compare_v1(const void*x,const unsigned char*a,const unsigned char*b) {
    const spx_copy_keys_order_v1*o=x;
    for(uint32_t k=0;k<o->count;++k){uint32_t f=o->keys[k];
        uint64_t p,q;memcpy(&p,a+f*sizeof(p),sizeof(p));memcpy(&q,b+f*sizeof(q),sizeof(q));
        p=spx_copy_vec_key(o->tags[f],p);q=spx_copy_vec_key(o->tags[f],q);
        if(p!=q)return(p>q)==(o->descending[k]==0)?1:-1;
    }
    return 0;
}
static __attribute__((unused)) spx_status_token spx_copy_vec_sort_keys(
    struct spx_context*c,spx_vec_v1*s,uint64_t width,const uint32_t*tags,
    uint32_t count,const uint32_t*keys,const uint32_t*descending,spx_vec_v1*r
){
    struct spx_vec_authority_entry*e=spx_copy_vec_check(c,s,width);
    spx_sort_keys_check((uint32_t)width,count,keys,descending);
    spx_copy_keys_order_v1 order={tags,count,keys,descending};
    spx_vec_sort_rows_v1((unsigned char*)(void*)s->ptr,s->len/width,(size_t)width*sizeof(uint64_t),&order,spx_copy_keys_compare_v1);
    spx_copy_vec_commit(c,s,e,r);return SPX_STATUS_SUCCESS;
}
