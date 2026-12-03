# Prefer splitting the value over breaking the subscript in an attribute target.
my_object.elemnt[0].subelement = SomeEnumName.VERY_VERY_VERY_LONG_ENUM_VALUE_DESCeeeeeebbbdddddddddddddddddeeeddddd

records[request_id].payload.encoding = some_function_with_a_name_long_enough_to_exceed_the_line_width("argument")
records_by_request_id[request_id] = some_function_with_a_name_long_enough_to_exceed_the_line_width("argument")
factory(request_id).payload.encoding = some_function_with_a_name_long_enough_to_exceed_the_line_width("argument")

# If the call's opening parenthesis fits, split the argument list instead.
records[request_id].payload = make_payload(first_argument_with_a_long_name, second_argument_with_a_long_name)

# Splitting the target avoids an extra indent that would make the argument or index too wide.
records[request_id].delivery_configuration = resolve_shipping_configuration_for_destination("Carrier requires a postal code for international deliveries to this destination.")
an_unusually_verbose_package_record_cache[lookup_key].windows_by_region.delivery = receiver[shipping_statusshipping_statusshipping_statusshipping_statusshipping_statusxxxxxxx].description

# A list can also split without adding parentheses around the value.
records[request_id].payload = [first_item_with_a_long_name, second_item_with_a_long_name]

# Split the target if it cannot fit on one line by itself.
records["a_key_whose_name_is_long_enough_that_the_target_must_break_even_with_a_short_value"].payload = x

# A comment or a magic trailing comma can force the target to break.
records[
    request_id  # Preserve the index comment.
].payload = default_payload
records[request_id, version,].payload = default_payload

# A split target may still need parentheses around the value, with or without a magic comma.
cache[row, column,].estimated_delivery_window = ShippingDefaults.DEFAULT_DELIVERY_WINDOW_FOR_INTERNATIONAL_SHIPMENTS
cache[deployment_group_identifier_for_international_shipping].estimated_delivery_window = ShippingDefaults.DEFAULT_DELIVERY_WINDOW_FOR_INTERNATIONAL_SHIPMENTS
cache[deployment_group_identifier_for_international_shipping].estimated_delivery_window = lookup(very_long_international_shipping_window_identifier, other_shipping_window_identifier)

# Keep the inner comment separate from the statement's directive.
cache[row, column,].estimated_delivery_window = (
    ShippingDefaults.DEFAULT_DELIVERY_WINDOW_FOR_INTERNATIONAL_SHIPMENTS  # fallback
)  # type: ignore[assignment]

# Keep the existing layout for string values.
cache[row, column].estimated_delivery_window = "Default delivery window for international tracked parcels and letters"

# Empty calls and synthetic parentheses on numeric receivers are not split points.
make_record().field = UNSPLITTABLE_UNSPLITTABLE_UNSPLITTABLE_UNSPLITTABLE_UNSPLITTABLE_UNSPLITTABLE_CONFIGURATION_VALUE
1 .real = PROTOCOL_PROTOCOL_PROTOCOL_PROTOCOL_PROTOCOL_PROTOCOL_PROTOCOL_PROTOCOL_CONSTANT

# Preserve parentheses explicitly placed around the first target.
(records[request_id].payload) = default_payload
