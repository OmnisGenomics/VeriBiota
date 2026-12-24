#pragma once

#include <stdbool.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
  double t;
  const long long *counts;
  size_t counts_len;
  const double *conc;
  size_t conc_len;
} VeribiotaSnapshot;

typedef struct {
  double t;
  bool any_neg;
  bool violated;
  double max_abs_drift;
  double max_rel_drift;
} VeribiotaOutcome;

// sig_mode: 0=unsigned, 1=signed-soft, 2=signed-enforced
int veribiota_checks_init(const char *jwks_json,
                          const char *checks_json,
                          int sig_mode);

// Returns 0 on success, 2 on invariant violation, 3 if an expression is
// indeterminate, -1 on internal errors. Both 2 and 3 set violated for legacy callers.
int veribiota_checks_eval(const VeribiotaSnapshot *snap,
                          VeribiotaOutcome *out);

// One row-major matrix, 8-byte aligned. counts=0 for double, 1 for int64.
// Supply rows*width elements and a separate writable status[rows].
// Return -1 on invalid arguments or missing plan. On return 0 inspect EVERY
// status: 0 pass, 1 invalid row/domain, 2 violation, 3 indeterminate.
int veribiota_checks_batch(const void *data, size_t rows, size_t width,
                           int counts, unsigned char *status);

void veribiota_checks_free(void);

#ifdef __cplusplus
}
#endif

