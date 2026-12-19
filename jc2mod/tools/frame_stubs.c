/* rsbegin.o registers DWARF frame tables for unwinding. With panic=abort nothing unwinds, and zig's libunwind does
   not provide these two legacy libgcc entry points, so they are no-ops here. */
void __register_frame_info(const void *eh, void *obj) { (void)eh; (void)obj; }
void *__deregister_frame_info(const void *eh) { (void)eh; return 0; }
