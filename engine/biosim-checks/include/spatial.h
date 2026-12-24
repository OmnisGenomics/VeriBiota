#ifndef VERIBIOTA_SPATIAL_H
#define VERIBIOTA_SPATIAL_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct Spatial Spatial;
/* Returns NULL on invalid input. The plan owns all compiled data. */
Spatial *veribiota_spatial_new(const uint8_t *json, size_t bytes);
/* Keep all buffers alive and immutable. lengths are in doubles.
   Returns 0 on match, 1 on invalid input or undefined replay, 2 on mismatch. */
int32_t veribiota_spatial_verify(const Spatial *plan, const double *const *fields,
                                const size_t *lengths, size_t count);
/* Release once, after concurrent readers have finished. */
void veribiota_spatial_free(Spatial *plan);
#ifdef __cplusplus
}
#endif
#endif
