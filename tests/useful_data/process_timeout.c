/* Deterministic callback evidence for process_run_checked; no process is launched.
   Prefix with process_alloc_fixture.c and the generated source. */
#undef malloc
#undef calloc
#undef free
#include <stdio.h>
#include <string.h>
enum first_result {
    FIRST_TIMEOUT, FIRST_TIMEOUT_PARTIAL, FIRST_SUCCESS, FIRST_STATUS,
    FIRST_NO_LENGTH, FIRST_EMPTY, FIRST_SHORT, FIRST_BAD_VERSION,
    FIRST_LENGTH_MISMATCH, FIRST_OVER_CAPACITY, FIRST_OVER_STDOUT
};
struct scenario {
    enum first_result first;
    uint32_t first_status;     /* used by FIRST_STATUS */
    uint32_t second_status;    /* 0 publishes the expected exit */
    uint32_t settle_status[3]; /* in call order */
    bool settle_absent;
    uint32_t expected;         /* 0 is semantic success */
    bool matched;
    unsigned runs, settlements;
};
static const struct scenario *active=NULL;
static unsigned runs=0,settlements=0;
static void publish(uint8_t *out,uint64_t capacity,uint64_t *written) {
    memset(out,0,(size_t)capacity);
    out[0]=1;out[8]=28;out[16]=1;out[24]=1;out[32]=65;out[33]=33;
    *written=34;
}
static uint32_t run(void *context,uint64_t tool,spx_slice_u8_v1 argv,uint64_t argc,
    spx_slice_u8_v1 input,uint64_t input_length,uint64_t timeout,uint64_t maxout,uint64_t maxerr,
    uint8_t *out,uint64_t capacity,uint64_t *written) {
    assert(context==(void *)&runs);
    ++runs;
    assert(runs<=2 && tool==(runs==1?7u:8u));
    /* The first run must be settled before a second is admitted. */
    assert(settlements==runs-1);
    assert(argc==4 && argv.len==4 && input.len==0 && input_length==0);
    assert(timeout==100 && maxout==2 && maxerr==2 && capacity==36);
    for(unsigned i=0;i<4;++i)assert(argv.ptr[i]==0);
    if(runs==2){
        if(active->second_status!=0)return active->second_status;
        publish(out,capacity,written);
        return 0;
    }
    switch(active->first){
    case FIRST_TIMEOUT: return 4;
    case FIRST_TIMEOUT_PARTIAL: publish(out,capacity,written); return 4;
    case FIRST_STATUS: return active->first_status;
    case FIRST_NO_LENGTH: return 0;
    default: break;
    }
    publish(out,capacity,written);
    switch(active->first){
    case FIRST_EMPTY: *written=0; break;
    case FIRST_SHORT: *written=31; break;
    case FIRST_BAD_VERSION: out[0]=2; break;
    case FIRST_LENGTH_MISMATCH: *written=33; break;
    case FIRST_OVER_CAPACITY: *written=37; break;
    case FIRST_OVER_STDOUT: out[16]=3;out[24]=0;*written=35; break;
    default: break;
    }
    return 0;
}
static uint32_t settle(void *context) {
    assert(context==(void *)&runs);
    assert(settlements<3);
    return active->settle_status[settlements++];
}
static int invoke(const struct scenario *selected) {
    active=selected;runs=0;settlements=0;
    struct spx_language_command_input_v1 input={0};
    struct spx_language_command_result_v1 output;
    const struct spx_process_callbacks_v1 callbacks={&runs,run,selected->settle_absent?NULL:settle};
    memset(&output,0x5a,sizeof(output));
    if(spx_process_command_run_v1(&input,NULL,&callbacks,&output)!=1)return 1;
    if(runs!=selected->runs)return 2;
    if(settlements!=selected->settlements)return 3;
    if(process_live_allocations!=0)return 4;
    if(selected->expected==0){
        if(!output.semantic_success||output.matched!=selected->matched)return 5;
        if(output.stdout_length!=4||output.stderr_length!=4)return 6;
        for(unsigned i=0;i<4;++i)if(output.stdout_bytes[i]!=0||output.stderr_bytes[i]!=0)return 7;
    } else if(output.semantic_success||output.matched||output.stdout_length||output.stderr_length||
        output.status_code!=selected->expected||strcmp(output.status_domain,"semaprax.process.v1"))return 8;
    return 0;
}
static const struct scenario scenarios[]={
    /* Confirmed expiry continues to the second call, discarding partial bytes. */
    {.first=FIRST_TIMEOUT,.matched=true,.runs=2,.settlements=2},
    {.first=FIRST_TIMEOUT_PARTIAL,.matched=true,.runs=2,.settlements=2},
    /* An ordinary first result is not a timeout and is never retried. */
    {.first=FIRST_SUCCESS,.matched=false,.runs=1,.settlements=1},
    /* Unconfirmed expiry stays a sticky timeout, whatever final settlement says. */
    {.first=FIRST_TIMEOUT,.settle_status={7,0,0},.expected=4,.runs=1,.settlements=2},
    {.first=FIRST_TIMEOUT_PARTIAL,.settle_status={7,7,0},.expected=4,.runs=1,.settlements=2},
    {.first=FIRST_TIMEOUT,.settle_absent=true,.expected=4,.runs=1,.settlements=0},
    /* No other failure is recoverable or triggers the extra settlement. */
    {.first=FIRST_STATUS,.first_status=1,.expected=1,.runs=1,.settlements=1},
    {.first=FIRST_STATUS,.first_status=2,.expected=2,.runs=1,.settlements=1},
    {.first=FIRST_STATUS,.first_status=3,.expected=3,.runs=1,.settlements=1},
    {.first=FIRST_STATUS,.first_status=5,.expected=5,.runs=1,.settlements=1},
    {.first=FIRST_STATUS,.first_status=6,.expected=6,.runs=1,.settlements=1},
    {.first=FIRST_STATUS,.first_status=7,.expected=7,.runs=1,.settlements=1},
    /* Status 0 must carry a full v1 wire; empty output cannot imitate expiry. */
    {.first=FIRST_NO_LENGTH,.expected=6,.runs=1,.settlements=1},
    {.first=FIRST_EMPTY,.expected=6,.runs=1,.settlements=1},
    {.first=FIRST_SHORT,.expected=6,.runs=1,.settlements=1},
    {.first=FIRST_BAD_VERSION,.expected=6,.runs=1,.settlements=1},
    {.first=FIRST_LENGTH_MISMATCH,.expected=6,.runs=1,.settlements=1},
    {.first=FIRST_OVER_CAPACITY,.expected=5,.runs=1,.settlements=1},
    {.first=FIRST_OVER_STDOUT,.expected=5,.runs=1,.settlements=1},
    /* Final settlement still decides publication, with or without recovery. */
    {.first=FIRST_TIMEOUT,.settle_status={0,7,0},.expected=7,.runs=2,.settlements=2},
    {.first=FIRST_SUCCESS,.settle_status={7,0,0},.expected=7,.runs=1,.settlements=1},
    /* Failures of the second call keep the same rules. */
    {.first=FIRST_TIMEOUT,.second_status=6,.expected=6,.runs=2,.settlements=2},
    {.first=FIRST_TIMEOUT,.second_status=4,.matched=false,.runs=2,.settlements=3},
    {.first=FIRST_TIMEOUT,.second_status=4,.settle_status={0,7,0},.expected=4,.runs=2,.settlements=3},
};
int main(int argc,char **argv) {
    if(argc>1){
        /* Both must abort. Returning zero exposes an accepted unknown status. */
        static const struct scenario unknown_run={.first=FIRST_STATUS,.first_status=99,.runs=1,.settlements=1};
        static const struct scenario unknown_settle={.first=FIRST_TIMEOUT,.settle_status={99,0,0},.runs=1,.settlements=1};
        (void)invoke(strcmp(argv[1],"unknown-settlement")==0?&unknown_settle:&unknown_run);
        return 0;
    }
    for(int repeat=0;repeat<2;++repeat){
        for(unsigned i=0;i<sizeof(scenarios)/sizeof(scenarios[0]);++i){
            int code=invoke(&scenarios[i]);
            if(code!=0){fprintf(stderr,"process timeout scenario %u failed check %d\n",i,code);return 1;}
            /* A failed command leaves no state behind for the next one. */
            code=invoke(&scenarios[0]);
            if(code!=0){fprintf(stderr,"recovery after scenario %u failed check %d\n",i,code);return 1;}
        }
    }
    return 0;
}
