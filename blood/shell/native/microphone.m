#import <AVFoundation/AVFoundation.h>

/* 0 when the person was not asked yet, 1 and 2 for a refusal, 3 when allowed. */
int32_t nz_shell_microphone(void) { return (int32_t)[AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio]; }

/* Shows the system's question and waits for the answer. */
void nz_shell_ask_for_microphone(double within_s) {
  dispatch_semaphore_t answered = dispatch_semaphore_create(0);
  [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                           completionHandler:^(BOOL allowed) {
                             (void)allowed;
                             dispatch_semaphore_signal(answered);
                           }];
  dispatch_semaphore_wait(answered, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(within_s * NSEC_PER_SEC)));
}
