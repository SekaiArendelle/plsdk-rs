#ifndef PLSDK_H
#define PLSDK_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Opaque experiment handle. Create or load it with this library. */
typedef struct PlsdkExperiment PlsdkExperiment;

/** Current ABI version (1). */
uint32_t plsdk_abi_version(void);

/**
 * Allocates an empty experiment.
 *
 * The caller owns the returned handle and must release it exactly once with
 * plsdk_experiment_free(). A handle is not thread-safe: callers must serialize
 * all access, and must not use it after freeing it.
 */
PlsdkExperiment *plsdk_experiment_new(void);

/**
 * Frees a handle created by plsdk_experiment_new() or plsdk_experiment_load().
 * Passing NULL is a no-op. The handle must not be accessed concurrently.
 */
void plsdk_experiment_free(PlsdkExperiment *experiment);

/** Returns the element count, or zero for NULL. */
size_t plsdk_experiment_element_count(const PlsdkExperiment *experiment);

/** Returns the wire count, or zero for NULL. */
size_t plsdk_experiment_wire_count(const PlsdkExperiment *experiment);

/**
 * Adds one element from a UTF-8, NUL-terminated JSON string using the .plsav
 * element shape (ModelID, Identifier, Position, Rotation, Properties, Label).
 * The input is borrowed only for this call.
 */
int32_t plsdk_experiment_add_element_json(PlsdkExperiment *experiment,
                                          const char *json);

/**
 * Adds an undirected wire. Pin labels are the numeric labels used in .plsav.
 * Colour codes: 0 black, 1 blue, 2 red, 3 green, 4 yellow. Any other colour
 * code is a model error. Identifier strings are borrowed UTF-8 C strings.
 */
int32_t plsdk_experiment_add_wire(PlsdkExperiment *experiment,
                                 const char *source_id,
                                 uint8_t source_pin,
                                 const char *target_id,
                                 uint8_t target_pin,
                                 int32_t color);

/** Removes the element with this identifier and all its incident wires. */
int32_t plsdk_experiment_remove_element(PlsdkExperiment *experiment,
                                        const char *identifier);

/** Writes the experiment as a .plsav file at the UTF-8 path. */
int32_t plsdk_experiment_save(const PlsdkExperiment *experiment,
                              const char *path);

/**
 * Loads a .plsav file. Returns NULL on failure; inspect plsdk_last_error().
 * The returned handle is owned by the caller and must be freed exactly once.
 */
PlsdkExperiment *plsdk_experiment_load(const char *path);

/**
 * Returns a newly allocated copy of the subject, or NULL if absent or if it
 * contains an interior NUL. The caller owns a non-NULL result and must free it
 * exactly once with plsdk_string_free().
 */
char *plsdk_experiment_subject(const PlsdkExperiment *experiment);

/**
 * Frees a string returned by this library. NULL is a no-op. Passing any other
 * pointer or freeing a string more than once is undefined behavior.
 */
void plsdk_string_free(char *string);

/**
 * Returns the current thread's latest error as a NUL-terminated UTF-8 string,
 * or a static empty string when no error is recorded. The pointer remains valid
 * until the next ABI call on this thread and must not be freed.
 */
const char *plsdk_last_error(void);

/*
 * Status codes:
 *   0 success; 1 null pointer; 2 invalid UTF-8; 3 model/serialization error;
 *   4 I/O error; 5 panic caught at the ABI boundary.
 *
 * All input strings must be valid readable NUL-terminated UTF-8 for the call.
 * Experiment handles must originate from this library, remain live, and be
 * accessed by only one thread at a time. Do not use a handle after freeing it.
 * No Send/Sync or concurrent-use guarantee is provided for handles.
 */

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* PLSDK_H */
