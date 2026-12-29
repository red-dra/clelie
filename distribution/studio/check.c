// Smoke-test a game module in a fresh JavaScriptCore context. Unlike the
// jsc shell, this context has no host callbacks, file, network or process API.
#include <JavaScriptCore/JavaScript.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <unistd.h>

int main(void) {
    struct rlimit cpu = {5, 5};
    if (setrlimit(RLIMIT_CPU, &cpu)) return 2;
    alarm(8);
    const size_t limit = 1024 * 1024;
    char *source = calloc(limit + 1, 1);
    if (!source || fread(source, 1, limit, stdin) == limit || ferror(stdin)) return 2;
    JSGlobalContextRef ctx = JSGlobalContextCreate(NULL);
    JSStringRef script = JSStringCreateWithUTF8CString(source);
    free(source);
    JSValueRef error = NULL;
    JSValueRef result = JSEvaluateScript(ctx, script, NULL, NULL, 1, &error);
    int success = !error && result && JSValueIsBoolean(ctx, result) && JSValueToBoolean(ctx, result);
    JSStringRelease(script);
    JSGlobalContextRelease(ctx);
    return success ? 0 : 1;
}
