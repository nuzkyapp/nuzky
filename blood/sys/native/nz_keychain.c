#include <CoreFoundation/CoreFoundation.h>
#include <Security/Security.h>

#include "nz_bytes.h"

static CFMutableDictionaryRef query(const uint8_t *service, size_t service_len, const uint8_t *account,
                                    size_t account_len) {
  CFMutableDictionaryRef q =
      CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  CFStringRef s = CFStringCreateWithBytes(NULL, service, (CFIndex)service_len, kCFStringEncodingUTF8, false);
  CFStringRef a = CFStringCreateWithBytes(NULL, account, (CFIndex)account_len, kCFStringEncodingUTF8, false);
  CFDictionarySetValue(q, kSecClass, kSecClassGenericPassword);
  CFDictionarySetValue(q, kSecAttrService, s);
  CFDictionarySetValue(q, kSecAttrAccount, a);
  CFRelease(s);
  CFRelease(a);
  return q;
}

int32_t nz_keychain_add(const uint8_t *service, size_t service_len, const uint8_t *account, size_t account_len,
                        const uint8_t *secret, size_t secret_len) {
  CFMutableDictionaryRef q = query(service, service_len, account, account_len);
  CFDataRef d = CFDataCreate(NULL, secret, (CFIndex)secret_len);
  CFDictionarySetValue(q, kSecValueData, d);
  OSStatus status = SecItemAdd(q, NULL);
  CFRelease(d);
  CFRelease(q);
  return status;
}

int32_t nz_keychain_update(const uint8_t *service, size_t service_len, const uint8_t *account, size_t account_len,
                           const uint8_t *secret, size_t secret_len) {
  CFMutableDictionaryRef q = query(service, service_len, account, account_len);
  CFDataRef d = CFDataCreate(NULL, secret, (CFIndex)secret_len);
  const void *key = kSecValueData, *value = d;
  CFDictionaryRef change =
      CFDictionaryCreate(NULL, &key, &value, 1, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  OSStatus status = SecItemUpdate(q, change);
  CFRelease(change);
  CFRelease(d);
  CFRelease(q);
  return status;
}

nz_bytes *nz_keychain_get(const uint8_t *service, size_t service_len, const uint8_t *account, size_t account_len,
                          int32_t *status) {
  CFMutableDictionaryRef q = query(service, service_len, account, account_len);
  CFDictionarySetValue(q, kSecReturnData, kCFBooleanTrue);
  CFTypeRef found = NULL;
  *status = SecItemCopyMatching(q, &found);
  CFRelease(q);
  if (*status != errSecSuccess || !found) return NULL;
  nz_bytes *secret = nz_bytes_of(CFDataGetBytePtr(found), (size_t)CFDataGetLength(found));
  CFRelease(found);
  return secret;
}

int32_t nz_keychain_delete(const uint8_t *service, size_t service_len, const uint8_t *account, size_t account_len) {
  CFMutableDictionaryRef q = query(service, service_len, account, account_len);
  OSStatus status = SecItemDelete(q);
  CFRelease(q);
  return status;
}

nz_bytes *nz_keychain_message(int32_t status) {
  CFStringRef s = SecCopyErrorMessageString(status, NULL);
  if (!s) return NULL;
  char text[1024];
  nz_bytes *message =
      CFStringGetCString(s, text, sizeof text, kCFStringEncodingUTF8) ? nz_bytes_of(text, strlen(text)) : NULL;
  CFRelease(s);
  return message;
}
