/* Only the standalone entry binds a scope. A child starts with no owner.
   The owner alone changes the lifecycle flags; job and stopping are
   protected by lock. One synchronous submitter, one non-nesting worker. */
#define SPX_PAIR_SCOPE 1
struct spx_pair_scope {
    struct spx_context *context;
    pthread_mutex_t lock;
    pthread_cond_t changed;
    pthread_t thread;
    struct spx_pair_job *job;
    bool seen, attempted, started, stopping;
};
static _Thread_local struct spx_pair_scope *spx_pair_owner;

static void spx_pair_check(int error) {
    if (error) spx_runtime_invariant_failure("scoped worker synchronization");
}

static void *spx_pair_loop(void *arg) {
    struct spx_pair_scope *scope = arg;
    spx_pair_check(pthread_mutex_lock(&scope->lock));
    for (;;) {
        while (!scope->job && !scope->stopping)
            spx_pair_check(pthread_cond_wait(&scope->changed, &scope->lock));
        if (scope->stopping) break;
        struct spx_pair_job *job = scope->job;
        spx_pair_check(pthread_mutex_unlock(&scope->lock));
        spx_pair_worker(job);
        spx_pair_check(pthread_mutex_lock(&scope->lock));
        scope->job = NULL;
        spx_pair_check(pthread_cond_signal(&scope->changed));
    }
    spx_pair_check(pthread_mutex_unlock(&scope->lock));
    return NULL;
}

static void spx_pair_destroy(struct spx_pair_scope *scope) {
    spx_pair_check(pthread_cond_destroy(&scope->changed));
    spx_pair_check(pthread_mutex_destroy(&scope->lock));
}

static bool spx_pair_send(struct spx_pair_scope *scope, struct spx_pair_job *job) {
    if (!scope->attempted) {
        scope->attempted = true;
        if (pthread_mutex_init(&scope->lock, NULL)) return false;
        if (pthread_cond_init(&scope->changed, NULL)) {
            spx_pair_check(pthread_mutex_destroy(&scope->lock));
            return false;
        }
        if (pthread_create(&scope->thread, NULL, spx_pair_loop, scope)) {
            spx_pair_destroy(scope);
            return false;
        }
        scope->started = true;
    }
    if (!scope->started) return false;
    spx_pair_check(pthread_mutex_lock(&scope->lock));
    if (scope->job) spx_runtime_invariant_failure("second scoped worker job");
    scope->job = job;
    spx_pair_check(pthread_cond_signal(&scope->changed));
    spx_pair_check(pthread_mutex_unlock(&scope->lock));
    return true;
}

static void spx_pair_drain(struct spx_pair_scope *scope) {
    spx_pair_check(pthread_mutex_lock(&scope->lock));
    while (scope->job)
        spx_pair_check(pthread_cond_wait(&scope->changed, &scope->lock));
    spx_pair_check(pthread_mutex_unlock(&scope->lock));
}

static void spx_pair_close(struct spx_pair_scope *scope) {
    if (!scope->started) return;
    spx_pair_check(pthread_mutex_lock(&scope->lock));
    if (scope->job) spx_runtime_invariant_failure("undrained scoped worker job");
    scope->stopping = true;
    spx_pair_check(pthread_cond_signal(&scope->changed));
    spx_pair_check(pthread_mutex_unlock(&scope->lock));
    spx_pair_check(pthread_join(scope->thread, NULL));
    spx_pair_destroy(scope);
}
