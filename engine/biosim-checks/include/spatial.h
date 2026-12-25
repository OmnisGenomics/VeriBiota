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
/* Dense live plans only. Provider must set one pointer per species
   to consecutive immutable frames starting at first. Each pointer must
   remain valid until the next callback or return. Return zero on success.
   A nonzero provider result cancels verification with status 1. */
typedef int32_t (*VeriBiotaProvider)(size_t first, const double **fields,
                                    size_t count, size_t doubles_per_field);
int32_t veribiota_spatial_stream(const Spatial *plan, VeriBiotaProvider provider);
int32_t veribiota_spatial_stream_blocks(const Spatial *plan, size_t block_frames,
                                      VeriBiotaProvider provider);
/* One producer per worker. The worker owns its plan and thread.
   Pass block=0 to select a batch size by grid size. */
typedef struct Worker Worker;
/* Returns 0 for invalid input, 1 for synchronous replay, 2 for batched
   replay, or 3 for streaming. Supply distinct empty output slots. On
   success exactly one handle is returned. Use its existing free function. */
int32_t veribiota_adaptive_new(const uint8_t *json, size_t bytes,
                               Spatial **sync_plan, Worker **worker);
Worker *veribiota_worker_new(const uint8_t *json, size_t bytes, size_t block);
/* Begin returns the batch size, or zero on failure. Keep all allocations
   alive until finish returns. Lengths are in doubles for the whole run. */
size_t veribiota_worker_begin(Worker *, const double *const *fields,
                              const size_t *lengths, size_t count);
/* Publish cumulative completed frame count. Never write published cells. */
int32_t veribiota_worker_publish(Worker *, size_t end);
/* Call even on failure. An incomplete run returns 1. */
int32_t veribiota_worker_finish(Worker *);
void veribiota_worker_free(Worker *);
/* Release once, after concurrent readers have finished. */
void veribiota_spatial_free(Spatial *plan);
#ifdef __cplusplus
}
#endif
#endif
