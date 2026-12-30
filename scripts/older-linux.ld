/* Rust's library uses these two functions only if the system has them, and
   Axio never asks for what they do. They came with glibc 2.39. Merely naming
   them keeps the finished file from starting on anything older, so for the
   linker they are missing, as on an older system. Hidden, so that no other
   library in the process takes them from here.
   This needs Rust's own linker, LLD: GNU ld gives them the program's start
   address instead of 0, so they would seem to exist and calling one would
   crash. A test in scripts/test_rehearse.py checks it. */
HIDDEN(pidfd_spawnp = 0);
HIDDEN(pidfd_getpid = 0);
