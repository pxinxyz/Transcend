# Pipe transport

Standard output and standard error drain concurrently. After the process exits the waiter allows both readers up to 250 ms to finish before publishing the exit status. A descendant holding a pipe open cannot delay completion indefinitely. Readers still active at the deadline are cancelled.
