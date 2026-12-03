# Prefer splitting the value over breaking the subscript in an attribute target.
my_object.elemnt[0].subelement = SomeEnumName.VERY_VERY_VERY_LONG_ENUM_VALUE_DESCeeeeeebbbdddddddddddddddddeeeddddd

records[request_id].payload.encoding = some_function_with_a_name_long_enough_to_exceed_the_line_width("argument")
records_by_request_id[request_id] = some_function_with_a_name_long_enough_to_exceed_the_line_width("argument")
factory(request_id).payload.encoding = some_function_with_a_name_long_enough_to_exceed_the_line_width("argument")

# If the call's opening parenthesis fits, split the argument list instead.
records[request_id].payload = make_payload(first_argument_with_a_long_name, second_argument_with_a_long_name)

# A list can also split without adding parentheses around the value.
records[request_id].payload = [first_item_with_a_long_name, second_item_with_a_long_name]

# Split the target if it cannot fit on one line by itself.
records["a_key_whose_name_is_long_enough_that_the_target_must_break_even_with_a_short_value"].payload = x

# A comment or a magic trailing comma can force the target to break.
records[
    request_id  # Preserve the index comment.
].payload = default_payload
records[request_id, version,].payload = default_payload

# Preserve parentheses explicitly placed around the first target.
(records[request_id].payload) = default_payload
