# A read before the handler doesn't use the exception target. An earlier
# binding can survive either handler, so the later reads and deletion are valid
# for the purposes of F821.
e = None
print(e)
try:
    0 / 1
except Exception as e:
    ...
print(e)
try:
    1 / 0
except ZeroDivisionError as e:
    ...
print(e)
del e
print(e)  # The explicit deletion leaves no binding.


def local_reproducer():
    e = None
    print(e)
    try:
        0 / 1
    except Exception as e:
        ...
    print(e)
    try:
        1 / 0
    except ZeroDivisionError as e:
        ...
    print(e)
    del e
    print(e)


def used_only_by_deletion():
    e = None
    try:
        pass
    except Exception as e:
        pass
    del e


def assignment_in_comprehension():
    # The assignment binds in this function, not the comprehension.
    [(e := item) for item in (1,)]
    try:
        pass
    except Exception as e:
        pass
    del e


def no_earlier_binding():
    try:
        pass
    except Exception as e:
        pass
    print(e)
    del e


module_name = None


def cannot_delete_module_name():
    try:
        pass
    except Exception as module_name:
        pass
    del module_name


def cannot_delete_enclosing_name():
    enclosing_name = None
    print(enclosing_name)

    def inner():
        try:
            pass
        except Exception as enclosing_name:
            pass
        del enclosing_name


def multiple_handlers():
    try:
        pass
    except ValueError as e:
        print(e)
    except TypeError as e:
        pass


def nested_handlers():
    try:
        pass
    except ValueError as e:
        print(e)
        try:
            pass
        except TypeError as e:
            pass
        print(e)


def declared_global():
    global module_name
    print(module_name)
    try:
        pass
    except ValueError as module_name:
        pass
    try:
        pass
    except TypeError as module_name:
        pass
    del module_name
    print(module_name)


def declared_nonlocal():
    e = None

    def inner():
        nonlocal e
        print(e)
        try:
            pass
        except ValueError as e:
            pass
        try:
            pass
        except TypeError as e:
            pass
        del e
        print(e)


def rebind_after_handler_cleanup():
    e = None

    def inner():
        global module_name
        nonlocal e
        try:
            pass
        except ValueError as module_name:
            pass
        except TypeError as e:
            pass
        # These assignments still honor the declarations.
        module_name = 1
        e = 1


# A builtin can be read after cleanup, but there is no module name to delete.
try:
    pass
except Exception as len:
    pass
print(len)
del len
