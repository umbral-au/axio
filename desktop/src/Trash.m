#import <Foundation/Foundation.h>

// Moves a folder to the user's Trash. `said` is then where it is now. If that
// fails the folder is where it was, and `said` is why, in the system's words.
bool axio_trash(const char *path, char *said, size_t size) {
    @autoreleasepool {
        NSURL *folder = [NSURL fileURLWithFileSystemRepresentation:path
                                                       isDirectory:YES
                                                     relativeToURL:nil];
        NSURL *there = nil;
        NSError *error = nil;
        if ([NSFileManager.defaultManager trashItemAtURL:folder
                                        resultingItemURL:&there
                                                   error:&error]) {
            if (![there getFileSystemRepresentation:said maxLength:size]) {
                said[0] = 0;
            }
            return true;
        }
        strlcpy(said, error.localizedDescription.UTF8String ?: "", size);
        return false;
    }
}
