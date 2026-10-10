(.choices[0].message.tool_calls | length) > 0 and .choices[0].finish_reason == "tool_calls"
