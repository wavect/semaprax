typedef struct{const spx_leaf_layout_v1*layout;uint32_t count;const uint32_t*keys;const uint32_t*descending;}spx_leaf_keys_order_v1;
static __attribute__((unused)) int spx_leaf_keys_compare_v1(const void*x,const unsigned char*a,const unsigned char*b){
    const spx_leaf_keys_order_v1*o=x;
    for(uint32_t k=0;k<o->count;++k){uint32_t f=o->keys[k];
        spx_leaf_layout_v1 selected=*o->layout;selected.count=1;selected.kinds[0]=o->layout->kinds[f];selected.offsets[0]=o->layout->offsets[f];
        int order=o->descending[k]?spx_leaf_compare(b,a,&selected):spx_leaf_compare(a,b,&selected);
        if(order)return order;
    }
    return 0;
}
static __attribute__((unused)) spx_status_token spx_leaf_sort_keys(
    struct spx_context*c,spx_vec_v1*s,const spx_leaf_layout_v1*d,
    uint32_t count,const uint32_t*keys,const uint32_t*descending,spx_vec_v1*r
){
    struct spx_vec_authority_entry*e=spx_leaf_check(c,s,d);
    spx_sort_keys_check(d->count,count,keys,descending);
    spx_leaf_keys_order_v1 order={d,count,keys,descending};
    spx_vec_sort_rows_v1((unsigned char*)(void*)s->ptr,s->len,d->stride,&order,spx_leaf_keys_compare_v1);
    spx_vec_transfer_result(c,s,e,r);return SPX_STATUS_SUCCESS;
}
