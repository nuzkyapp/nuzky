#include <jni.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>

#include "nuzky.h"

void nz_android_context(void *vm, void *context);

static JavaVM *vm;
static jclass engine;
static jmethodID event;
static pthread_key_t attached;

static void detach(void *env) {
  (void)env;
  (*vm)->DetachCurrentThread(vm);
}

static JNIEnv *current_env(void) {
  JNIEnv *env;
  if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) == JNI_OK) return env;
  if ((*vm)->AttachCurrentThread(vm, &env, NULL) != JNI_OK) return NULL;
  pthread_setspecific(attached, env);
  return env;
}

static jbyteArray to_bytes(JNIEnv *env, const char *text) {
  jsize len = (jsize)strlen(text);
  jbyteArray array = (*env)->NewByteArray(env, len);
  if (array) (*env)->SetByteArrayRegion(env, array, 0, len, (const jbyte *)text);
  return array;
}

static char *to_text(JNIEnv *env, jbyteArray array) {
  jsize len = (*env)->GetArrayLength(env, array);
  char *text = malloc((size_t)len + 1);
  if (!text) return NULL;
  (*env)->GetByteArrayRegion(env, array, 0, len, (jbyte *)text);
  text[len] = 0;
  return text;
}

static void listener(const char *kind, const char *json, const uint8_t *data, size_t len) {
  JNIEnv *env = current_env();
  if (!env) return;
  jstring name = (*env)->NewStringUTF(env, kind);
  jbyteArray text = to_bytes(env, json);
  jobject pixels = len ? (*env)->NewDirectByteBuffer(env, (void *)data, (jlong)len) : NULL;
  (*env)->CallStaticVoidMethod(env, engine, event, name, text, pixels);
  if ((*env)->ExceptionCheck(env)) {
    (*env)->ExceptionDescribe(env);
    (*env)->ExceptionClear(env);
  }
  (*env)->DeleteLocalRef(env, name);
  (*env)->DeleteLocalRef(env, text);
  if (pixels) (*env)->DeleteLocalRef(env, pixels);
}

JNIEXPORT jint JNI_OnLoad(JavaVM *jvm, void *reserved) {
  (void)reserved;
  vm = jvm;
  JNIEnv *env;
  if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) return JNI_ERR;
  pthread_key_create(&attached, detach);
  jclass found = (*env)->FindClass(env, "expo/modules/nuzkyengine/Engine");
  if (!found) return JNI_ERR;
  engine = (*env)->NewGlobalRef(env, found);
  event = (*env)->GetStaticMethodID(env, engine, "event", "(Ljava/lang/String;[BLjava/nio/ByteBuffer;)V");
  return event ? JNI_VERSION_1_6 : JNI_ERR;
}

JNIEXPORT void JNICALL Java_expo_modules_nuzkyengine_Engine_start(JNIEnv *env, jclass cls, jobject context) {
  (void)cls;
  nz_android_context(vm, (*env)->NewGlobalRef(env, context));
  nz_listen(listener);
}

JNIEXPORT jbyteArray JNICALL Java_expo_modules_nuzkyengine_Engine_call(JNIEnv *env, jclass cls, jbyteArray method,
                                                                       jbyteArray args) {
  (void)cls;
  char *name = to_text(env, method);
  char *json = to_text(env, args);
  char *answer = name && json ? nz_call(name, json) : NULL;
  free(name);
  free(json);
  jbyteArray out = to_bytes(env, answer ? answer : "{\"error\":\"No answer\"}");
  if (answer) nz_free(answer);
  return out;
}
