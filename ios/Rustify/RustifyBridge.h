#ifndef RUSTIFY_BRIDGE_H
#define RUSTIFY_BRIDGE_H

void *rustify_ios_new(void);
void rustify_ios_free(void *bridge);
char *rustify_ios_request(void *bridge, const char *action, const char *payload);
void rustify_ios_string_free(char *value);

#endif
