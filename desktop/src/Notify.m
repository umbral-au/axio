#import <Foundation/Foundation.h>
#import <UserNotifications/UserNotifications.h>
#import <stdatomic.h>
#import <stdbool.h>

// Whether macOS lets Axio show notifications. GPUI shows them, but it neither
// says what macOS answered nor leaves the time of the question to Axio.
enum { UNASKED = 1, ALLOWED, DENIED, UNAVAILABLE };

// How many looks began, and the number of the newest one that was answered,
// times 8, plus its answer.
static _Atomic uint64_t begun;
static _Atomic uint64_t known;

// Answers can overtake each other, and an older one says nothing new.
void axio_notifications_learn(uint64_t number, uint64_t answer) {
    uint64_t before = atomic_load(&known);
    while (number > before / 8 && !atomic_compare_exchange_weak(&known, &before, number * 8 + answer)) {
    }
}

bool axio_notifications_available(void) {
    NSBundle *app = NSBundle.mainBundle;
    return app.bundleIdentifier && [app.bundlePath.pathExtension isEqualToString:@"app"];
}

// How often macOS was asked for its notifications.
static _Atomic uint64_t reached;
uint64_t axio_notifications_reached(void) { return atomic_load(&reached); }

// UserNotifications ends a program that is not an app, such as a test. So
// nothing else here may call it.
static UNUserNotificationCenter *reach(void) {
    if (!axio_notifications_available()) return nil;
    atomic_fetch_add(&reached, 1);
    return UNUserNotificationCenter.currentNotificationCenter;
}

uint64_t axio_notifications_answer(void) { return atomic_load(&known); }

// The first call can wait for the system's service. In turn, so that the
// numbers follow the order of the looks.
static dispatch_queue_t line(void) {
    static dispatch_queue_t line;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        line = dispatch_queue_create("au.umbral.axio.notifications", DISPATCH_QUEUE_SERIAL);
    });
    return line;
}

static void look(UNUserNotificationCenter *center, uint64_t number, bool refused) {
    [center getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *now) {
        switch (now.authorizationStatus) {
            case UNAuthorizationStatusNotDetermined:
                axio_notifications_learn(number, refused ? UNAVAILABLE : UNASKED);
                break;
            case UNAuthorizationStatusDenied:
                axio_notifications_learn(number, DENIED);
                break;
            default:
                axio_notifications_learn(number, ALLOWED);
        }
    }];
}

uint64_t axio_notifications_look(bool ask) {
    uint64_t number = atomic_fetch_add(&begun, 1) + 1;
    dispatch_async(line(), ^{
        @try {
            UNUserNotificationCenter *center = reach();
            if (!center) return axio_notifications_learn(number, UNAVAILABLE);
            if (!ask) return look(center, number, false);
            [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert | UNAuthorizationOptionSound
                                  completionHandler:^(BOOL granted, NSError *error) {
                // The user can take minutes, so this look is newer than any
                // that began meanwhile. Without an answer from them, an error
                // means that macOS won't ask for this copy of the app.
                look(center, atomic_fetch_add(&begun, 1) + 1, !granted && error);
            }];
        } @catch (NSException *problem) {
            axio_notifications_learn(number, UNAVAILABLE);
        }
    });
    return number;
}

void axio_notifications_sweep(bool (*stale)(const char *tag)) {
    dispatch_async(line(), ^{
        @try {
            UNUserNotificationCenter *center = reach();
            [center getDeliveredNotificationsWithCompletionHandler:^(NSArray<UNNotification *> *all) {
                NSMutableArray<NSString *> *gone = [NSMutableArray array];
                for (UNNotification *one in all) {
                    if (stale(one.request.identifier.UTF8String)) [gone addObject:one.request.identifier];
                }
                if (gone.count) [center removeDeliveredNotificationsWithIdentifiers:gone];
            }];
        } @catch (NSException *problem) {
        }
    });
}
