# Terminal registry

The reaper keeps a weak reference between ticks and exits after the registry is dropped. It removes expired sessions under the map lock, then terminates running transports after releasing the lock. Finished sessions require no additional kill.
