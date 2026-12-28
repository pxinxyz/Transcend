# Command execution

A completed blocking command projects the retained output once with the caller's byte budget. A detached command returns a cursor and a page of output. Pattern waits inspect already-buffered data once even with a zero timeout, then repeat the projection only when the write cursor advances. A missed pattern remains an error.
