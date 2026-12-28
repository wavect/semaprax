/* Private synchronous prototype for the two pinned, non-nesting units.
 * The caller alone owns the scope. Only job and stopping cross the mutex.
 * No pointer to a job outlives the dispatch that waits for its completion. */
struct trial_scope {
    pthread_mutex_t lock;
    pthread_cond_t changed;
    pthread_t thread;
    struct spx_pair_job *job;
    bool attempted, started, stopping;
};
static _Thread_local struct trial_scope *trial_owner;

static void trial_check(int error) {
    if (error) spx_runtime_invariant_failure("worker reuse synchronization");
}

static void *trial_loop(void *arg) {
    struct trial_scope *scope = arg;
    trial_check(pthread_mutex_lock(&scope->lock));
    for (;;) {
        while (!scope->job && !scope->stopping)
            trial_check(pthread_cond_wait(&scope->changed, &scope->lock));
        if (scope->stopping) break;
        struct spx_pair_job *job = scope->job;
        trial_check(pthread_mutex_unlock(&scope->lock));
        /* Original entry reconstructs the child and arena on every dispatch. */
        spx_pair_worker(job);
        trial_check(pthread_mutex_lock(&scope->lock));
        scope->job = NULL;
        trial_check(pthread_cond_signal(&scope->changed));
    }
    trial_check(pthread_mutex_unlock(&scope->lock));
    return NULL;
}

static void trial_destroy(struct trial_scope *scope) {
    trial_check(pthread_cond_destroy(&scope->changed));
    trial_check(pthread_mutex_destroy(&scope->lock));
}

static bool trial_send(struct spx_pair_job *job) {
    struct trial_scope *scope = trial_owner;
    if (!scope) return false;
    if (!scope->attempted) {
        scope->attempted = true;
        if (pthread_mutex_init(&scope->lock, NULL)) return false;
        if (pthread_cond_init(&scope->changed, NULL)) {
            trial_check(pthread_mutex_destroy(&scope->lock));
            return false;
        }
        if (pthread_create(&scope->thread, NULL, trial_loop, scope)) {
            trial_destroy(scope);
            return false;
        }
        scope->started = true;
    }
    if (!scope->started) return false;
    trial_check(pthread_mutex_lock(&scope->lock));
    if (scope->job) spx_runtime_invariant_failure("second outstanding pair");
    scope->job = job;
    trial_check(pthread_cond_signal(&scope->changed));
    trial_check(pthread_mutex_unlock(&scope->lock));
    return true;
}

static void trial_wait(void) {
    struct trial_scope *scope = trial_owner;
    trial_check(pthread_mutex_lock(&scope->lock));
    while (scope->job)
        trial_check(pthread_cond_wait(&scope->changed, &scope->lock));
    trial_check(pthread_mutex_unlock(&scope->lock));
}

static void trial_close(struct trial_scope *scope) {
    if (scope->started) {
        trial_check(pthread_mutex_lock(&scope->lock));
        if (scope->job) spx_runtime_invariant_failure("undrained pair");
        scope->stopping = true;
        trial_check(pthread_cond_signal(&scope->changed));
        trial_check(pthread_mutex_unlock(&scope->lock));
        trial_check(pthread_join(scope->thread, NULL));
        trial_destroy(scope);
    }
    trial_owner = NULL;
}
