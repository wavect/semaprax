/* POSIX subprocesses observe the actual unmodified fatal runtime. No signal
 * handler, longjmp, substituted runtime helper, or forced owner cleanup. */
#include <errno.h>
#include <signal.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>

static uint8_t *fault_borrowed_input;
static spx_slice_u8_v1 input_view(void) {
    return (spx_slice_u8_v1){.ptr=fault_borrowed_input,.len=sizeof fault_input};
}
static void context_init(struct spx_context *context, struct spx_status_entry *entries) {
    REQUIRE(spx_context_init(context, 74, entries, 16, NULL, NULL, NULL));
}
static spx_status_token invoke_codec(bool composed, struct spx_context *context, int64_t *result) {
    return composed ? FAULT_COMPOSE(context,input_view(),result)
                    : FAULT_DECODE(context,input_view(),result);
}
static size_t successful_call(bool composed,size_t selected) {
    struct spx_status_entry entries[16]; struct spx_context context={0};
    context_init(&context,entries);
    fault_attempts=0; fault_selected=selected;
    int64_t result=INT64_MIN;
    spx_status_token status=invoke_codec(composed,&context,&result);
    REQUIRE(status==SPX_STATUS_SUCCESS && result==724);
    REQUIRE(fixture_live==0 && fixture_allocations==fixture_frees);
    REQUIRE(context.call_depth==0 && context.borrowed_str_depth==0);
    /* A bounded fixture census, not a new language allocation allowance. */
    REQUIRE(fault_attempts>0 && fault_attempts<=4096);
    return fault_attempts;
}
static size_t baseline(bool composed) {
    return successful_call(composed,0);
}
enum fault_outcome { FAULT_VEC_STATUS, FAULT_STRING_STATUS, FAULT_BYTES_ABORT };
static void child(bool composed,size_t selected,int64_t *publication) {
    struct rlimit cores={0,0}; REQUIRE(setrlimit(RLIMIT_CORE,&cores)==0);
    struct spx_status_entry entries[16]; struct spx_context context={0};
    context_init(&context,entries);
    size_t allocated_before=fixture_allocations,freed_before=fixture_frees;
    fault_attempts=0;fault_selected=selected;
    spx_status_token status=invoke_codec(composed,&context,publication);
    /* Reaching here must be a recoverable Vec or String allocation refusal,
     * selected before cleanup. */
    REQUIRE(status!=SPX_STATUS_SUCCESS && fault_attempts==selected);
    const struct spx_normalized_status *normalized=spx_status_resolve(&context,status);
    REQUIRE(normalized!=NULL);
    bool string=!strcmp(normalized->domain_id,"semaprax.allocation.v1");
    REQUIRE(string || !strcmp(normalized->domain_id,"semaprax.vec.v1"));
    REQUIRE(normalized->code==(string?1:3) && *publication==INT64_MIN);
    REQUIRE(fixture_live==0 && fixture_allocations-allocated_before==selected-1);
    REQUIRE(fixture_frees-freed_before==selected-1);
    for(size_t slot=0;slot<512;++slot)REQUIRE(fixture_table[slot].pointer==NULL);
    REQUIRE(context.call_depth==0 && context.borrowed_str_depth==0);
    REQUIRE(context.status_arena.length==1);
    /* Recover with the same live invocation context; do not reset its arena or
     * production budget. Only the external one-shot injection is disarmed. */
    fault_selected=0;
    int64_t recovered=INT64_MIN;
    REQUIRE(invoke_codec(composed,&context,&recovered)==SPX_STATUS_SUCCESS);
    REQUIRE(recovered==724 && context.status_arena.length==1);
    REQUIRE(spx_status_resolve(&context,status)==normalized);
    REQUIRE(normalized->code==(string?1:3));
    REQUIRE(!strcmp(normalized->domain_id,string?"semaprax.allocation.v1":"semaprax.vec.v1"));
    REQUIRE(fixture_live==0 && fixture_allocations==fixture_frees);
    REQUIRE(context.call_depth==0 && context.borrowed_str_depth==0);
    _exit(string?43:42);
}
static enum fault_outcome observe_failure(bool composed, size_t selected, int64_t *publication) {
    int errors[2];
    REQUIRE(pipe(errors) == 0);
    *publication = INT64_MIN;
    pid_t pid = fork();
    REQUIRE(pid >= 0);
    if (pid == 0) {
        REQUIRE(close(errors[0]) == 0);
        REQUIRE(dup2(errors[1], STDERR_FILENO) == STDERR_FILENO);
        REQUIRE(close(errors[1]) == 0);
        child(composed, selected, publication);
    }
    REQUIRE(close(errors[1]) == 0);
    char message[256];
    size_t length = 0;
    for (;;) {
        REQUIRE(length < sizeof(message)-1);
        ssize_t n = read(errors[0], message+length, sizeof(message)-1-length);
        if (n < 0 && errno == EINTR) continue;
        REQUIRE(n >= 0);
        if (n == 0) break;
        length += (size_t)n;
    }
    message[length] = '\0';
    REQUIRE(close(errors[0]) == 0);
    int status;
    pid_t waited;
    do {
        waited = waitpid(pid, &status, 0);
    } while (waited < 0 && errno == EINTR);
    REQUIRE(waited == pid && *publication == INT64_MIN);
    if (WIFEXITED(status)) {
        REQUIRE(length == 0 && (WEXITSTATUS(status) == 42 || WEXITSTATUS(status) == 43));
        return WEXITSTATUS(status) == 42 ? FAULT_VEC_STATUS : FAULT_STRING_STATUS;
    }
    REQUIRE(WIFSIGNALED(status) && WTERMSIG(status) == SIGABRT);
    /* A fatal native allocation publishes no return value. The child's
     * post-failure heap settlement cannot be observed after SIGABRT. */
    const char *bytes_failure = "SEMAPRAX native runtime invariant failure: owned byte buffer allocation failed\n";
    if (strcmp(message, bytes_failure)) {
        fprintf(stderr, "unexpected allocation failure: composed=%d ordinal=%zu: %s", composed, selected, message);
    }
    REQUIRE(!strcmp(message, bytes_failure));
    return FAULT_BYTES_ABORT;
}
#ifdef FAULT_REJECT
#define REQUEST_PREFIX "{\"rows\":[{\"count\":255,\"sku\":\"a\"}],\"ok\":"
#define CONFIG_PREFIX ",\"config\":{\"retry\":2,\"label\":"
#define MALFORMED_PREFIX REQUEST_PREFIX "0" CONFIG_PREFIX "\""
#define CAPACITY_PREFIX REQUEST_PREFIX "true" CONFIG_PREFIX
#define DUPLICATE_PREFIX CAPACITY_PREFIX "\"\\u00e9\\u0000\","

static void rejects_before_carrier_allocation(void) {
    /* A late UTF-8 failure wins over the earlier wrong type of ok. A decoded
     * label above 16 bytes or a second decoded retry key fails schema validation
     * after previously visiting otherwise valid owning fields. */
    static const uint8_t malformed[] = MALFORMED_PREFIX "\xc3\x28\"}}";
    static const uint8_t capacity[] = CAPACITY_PREFIX
        "\"\\u00e9\\u00e9\\u00e9\\u00e9\\u00e9\\u00e9\\u00e9\\u00e9\\u0000\"}}";
    static const uint8_t duplicate[] = DUPLICATE_PREFIX "\"\\u0072etry\":3}}";
    static const struct {
        spx_slice_u8_v1 input;
        int64_t code;
        uint64_t offset;
        int64_t field;
    } cases[] = {
        {{malformed, sizeof malformed - 1}, 1, sizeof(MALFORMED_PREFIX) - 1, 0},
        {{capacity, sizeof capacity - 1}, 6, sizeof(CAPACITY_PREFIX) - 1, 2},
        {{duplicate, sizeof duplicate - 1}, 2, sizeof(DUPLICATE_PREFIX) - 1, 3},
    };
    struct spx_status_entry entries[16];
    struct spx_context context = {0};
    context_init(&context, entries);
    size_t acquisitions = fixture_allocations;
    size_t releases = fixture_frees;
    fault_attempts = 0;
    fault_selected = 1;
    for (size_t i = 0; i < sizeof cases / sizeof cases[0]; ++i) {
        int64_t observed = INT64_MIN;
        REQUIRE(FAULT_REJECT(&context, cases[i].input, cases[i].code, cases[i].offset,
                             cases[i].field, &observed) == SPX_STATUS_SUCCESS);
        REQUIRE(observed == 724 && fault_attempts == 0);
        REQUIRE(fixture_live == 0 && fixture_allocations == acquisitions && fixture_frees == releases);
        REQUIRE(context.call_depth == 0 && context.borrowed_str_depth == 0);
        REQUIRE(context.status_arena.length == 0);
    }
    fault_selected = 0;
    int64_t recovered = INT64_MIN;
    REQUIRE(invoke_codec(false, &context, &recovered) == SPX_STATUS_SUCCESS && recovered == 724);
    REQUIRE(fault_attempts > 0 && fixture_live == 0 && fixture_allocations == fixture_frees);
    REQUIRE(context.call_depth == 0 && context.borrowed_str_depth == 0);
    REQUIRE(context.status_arena.length == 0);
}
#undef DUPLICATE_PREFIX
#undef CAPACITY_PREFIX
#undef MALFORMED_PREFIX
#undef CONFIG_PREFIX
#undef REQUEST_PREFIX
#endif
int main(void) {
    REQUIRE(fixture_binary_stdout());
    /* The actual borrowed bytes live in a shared read-only mapping. A child
     * write cannot hide behind fork's private copy-on-write globals, including
     * at fatal sites: any such write yields a disallowed signal. */
    fault_borrowed_input=mmap(NULL,sizeof fault_input,PROT_READ|PROT_WRITE,
                              MAP_SHARED|MAP_ANONYMOUS,-1,0);
    REQUIRE(fault_borrowed_input!=MAP_FAILED);
    memcpy(fault_borrowed_input,fault_input,sizeof fault_input);
    REQUIRE(mprotect(fault_borrowed_input,sizeof fault_input,PROT_READ)==0);
#ifdef FAULT_REJECT
    rejects_before_carrier_allocation();
#endif
    size_t decoded=baseline(false),composed=baseline(true);
    REQUIRE(composed>decoded);
    /* The first encoder allocation must be unreachable from decode alone. */
    REQUIRE(successful_call(false,decoded+1)==decoded);
    int64_t *publication=mmap(NULL,sizeof(*publication),PROT_READ|PROT_WRITE,
                              MAP_SHARED|MAP_ANONYMOUS,-1,0);
    REQUIRE(publication!=MAP_FAILED);
    size_t returned=0,string_decode=0,string_encode=0,fatal_encode_bytes=0;
    for(unsigned repetition=0;repetition<2;++repetition){
        for(size_t selected=1;selected<=composed;++selected){
            enum fault_outcome observed=observe_failure(true,selected,publication);
            if(selected<=decoded && repetition==0){
                /* Exercise decode's own status/out boundary with the same allocation
                 * ordinal. A successful decode census alone cannot prove this. */
                REQUIRE(observe_failure(false,selected,publication)==observed);
            }
            if(selected==decoded+1){
                REQUIRE(observed==FAULT_BYTES_ABORT);
                ++fatal_encode_bytes;
            }else if(observed==FAULT_VEC_STATUS){
                ++returned;
            }else{
                REQUIRE(observed==FAULT_STRING_STATUS);
                if(selected<=decoded)++string_decode;else ++string_encode;
            }
            REQUIRE(!memcmp(fault_borrowed_input,fault_input,sizeof fault_input));
        }
    }
    REQUIRE(returned>0 && string_decode>0 && string_encode>0 && fatal_encode_bytes==2);
    REQUIRE(returned+string_decode+string_encode+fatal_encode_bytes==2*composed);
    REQUIRE(munmap(publication,sizeof(*publication))==0);
    /* Parent inventory is unchanged by subprocess fault observation. */
    REQUIRE(fixture_live==0 && fixture_allocations==fixture_frees);
    REQUIRE(baseline(true)==composed);
    REQUIRE(!memcmp(fault_borrowed_input,fault_input,sizeof fault_input));
    REQUIRE(munmap(fault_borrowed_input,sizeof fault_input)==0);
    (void)puts("native-ordinary-strings-settled");return 0;
}
