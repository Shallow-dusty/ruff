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


def immediate_closure():
    error = "old"
    print(error)
    try:
        raise ValueError("caught")
    except ValueError as error:
        print((lambda: error)())


def immediate_closure_before_handler():
    error = "old"
    print((lambda: error)())
    try:
        raise ValueError("caught")
    except ValueError as error:
        print("ignored")


def read_module_exception():
    return module_exception


module_exception = "previous"
print(module_exception)
try:
    raise ValueError("caught")
except ValueError as module_exception:
    print(read_module_exception())


def global_target():
    global module_exception
    try:
        raise ValueError("caught")
    except ValueError as module_exception:
        print(read_module_exception())


def nonlocal_target():
    error = "old"

    def read_error():
        return error

    def handler():
        nonlocal error
        try:
            raise ValueError("caught")
        except ValueError as error:
            print(read_error())

    handler()


# Removing the unused target must not make the erased binding survive by default.
cleared = "original"
print(cleared)
try:
    raise ValueError
except ValueError as cleared:
    pass
try:
    print(cleared)
except NameError:
    print("cleared")


def closure_after_handler(fail):
    try:
        if fail:
            raise ValueError
    except ValueError as error:
        return "caught"
    error = "later"

    def read():
        return error

    return read()


def closure_called_only_before_handler():
    error = "before"

    def read():
        return error

    print(read())
    del read
    try:
        raise ValueError
    except ValueError as error:
        print("handler")


annotation_target = "old"
print(annotation_target)


def annotated_argument(value: annotation_target):
    pass


try:
    raise ValueError("caught")
except ValueError as annotation_target:
    print(annotated_argument.__annotations__["value"])


alias_target = "old"
print(alias_target)
type Alias = alias_target
try:
    raise ValueError("caught")
except ValueError as alias_target:
    print(Alias.__value__)


def closure_defined_but_not_called():
    error = "old"
    print(error)

    def read():
        return error

    try:
        raise ValueError
    except ValueError as error:
        print(read.__name__)


def generator_advanced_in_handler():
    error = "old"
    print(error)
    pending = (error for _ in [None])
    try:
        raise ValueError("caught")
    except ValueError as error:
        print(next(pending))


class_annotation = "old"
print(class_annotation)


class AnnotatedClass:
    value: class_annotation


try:
    raise ValueError("caught")
except ValueError as class_annotation:
    print(AnnotatedClass.__annotations__["value"])


async def coroutine_awaited_in_handler():
    error = "old"
    print(error)

    async def read():
        return error

    try:
        raise ValueError("caught")
    except ValueError as error:
        print(await read())


async def coroutine_closed_without_running():
    error = "old"
    print(error)

    async def read():
        return error

    try:
        raise ValueError("caught")
    except ValueError as error:
        read().close()


def generator_created_in_handler():
    def values():
        yield error

    try:
        raise ValueError("caught")
    except ValueError as error:
        pending = values()
    error = "later"
    print(next(pending))


def generator_function_advanced_in_handler():
    error = "old"
    print(error)

    def values():
        yield error

    try:
        raise ValueError("caught")
    except ValueError as error:
        print(next(values()))
