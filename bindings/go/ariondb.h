/* ArionDB C interface. All strings are UTF-8 and end with a zero byte.
 * Functions that return char* give a JSON object, {"ok": ...} or
 * {"error": {"code": "...", "message": "..."}}, that must be passed to arion_free_string. */
#ifndef ARIONDB_H
#define ARIONDB_H
#ifdef __cplusplus
extern "C" {
#endif

typedef struct ArionDb ArionDb;

/* On success stores the handle in *db. options may be NULL. */
char *arion_open(const char *path, const char *passphrase, const char *options_json, ArionDb **db);
/* Thread-safe. */
char *arion_call(const ArionDb *db, const char *op, const char *args_json);
/* Saves and releases the database. The handle stays valid: later calls return "closed". */
char *arion_close(const ArionDb *db);
/* Frees the handle. No call may be running or follow. NULL is allowed. */
void arion_free(ArionDb *db);
void arion_free_string(char *s);

#ifdef __cplusplus
}
#endif
#endif
